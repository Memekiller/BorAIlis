// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llfloaterpay.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llfloaterbuy.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llfloaterbuycontents.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The agent's L$: its balance, payments, purchases, and the `money` event.
//! The checks are those of the Pay and Buy windows (`Interactions::confirm`):
//! an object is paid or bought only at the price it tells at that moment,
//! and never for more than the balance.

use super::super::App;
use super::waits::{Step, Wait};
use crate::interaction::{Action, menu_target, purchase_item};
use crate::ui::context::ObjectFacts;
use crate::world::objects::ObjKey;
use aurora_net::build::ObjectProps;
use aurora_net::{NetCommand, NetEvent};
use borailis_bridge::Llsd;
use borailis_bridge::events::Event;
use borailis_bridge::request::{Ticket, error};
use std::collections::VecDeque;
use uuid::Uuid;

/// How long an object may take to tell its prices or its offer.
const OFFER_SECS: f32 = 15.0;
/// FS_CONTENTS: the object's contents are sold, not the object.
const SALE_CONTENTS: u8 = 3;

struct Transaction {
    kind: i32,
    source: Uuid,
    dest: Uuid,
    incoming: bool,
    amount: i32,
    item: String,
    desc: String,
}

#[derive(Default)]
pub(super) struct Money {
    /// L$ the agent paid, spent and uploaded for since the viewer started.
    spent: i64,
    /// Reported once the balance that follows them is in.
    pending: Vec<Transaction>,
    /// The simulator may tell a transaction twice.
    seen: VecDeque<Uuid>,
}

impl Money {
    pub fn spend(&mut self, amount: i32) {
        self.spent += amount.max(0) as i64;
    }

    /// A MoneyBalanceReply that names a transaction which went through.
    pub fn observe(&mut self, me: Uuid, ev: &NetEvent) {
        let NetEvent::MoneyTransaction {
            id,
            success: true,
            kind,
            source,
            dest,
            amount,
            item,
            description,
            ..
        } = ev
        else {
            return;
        };
        if !id.is_nil() {
            if self.seen.contains(id) {
                return;
            }
            self.seen.push_back(*id);
            if self.seen.len() > 64 {
                self.seen.pop_front();
            }
        }
        self.pending.push(Transaction {
            kind: *kind,
            source: *source,
            dest: *dest,
            incoming: *dest == me && *source != me,
            amount: amount.saturating_abs(),
            item: item.clone(),
            desc: description.clone(),
        });
    }
}

/// A payment waiting for the object's prices (llSetPayPrice).
pub(super) struct PayObject {
    key: ObjKey,
    object: Uuid,
    amount: i32,
    desc: String,
}

/// A purchase waiting for the object's offer, then for its contents.
pub(super) struct Buy {
    root: Uuid,
    key: ObjKey,
    price: i32,
    offer: Option<Box<ObjectProps>>,
}

impl App {
    pub(super) fn borailis_money_events(&mut self) {
        if self.agent_bridge.money.pending.is_empty() {
            return;
        }
        let balance = self.world.balance.unwrap_or(0);
        for t in std::mem::take(&mut self.agent_bridge.money.pending) {
            self.borailis_emit(Event::Money {
                balance,
                amount: t.amount,
                kind: t.kind,
                source: t.source,
                dest: t.dest,
                incoming: t.incoming,
                item: t.item,
                desc: t.desc,
            });
        }
    }

    pub(super) fn borailis_balance(&mut self) -> Llsd {
        self.send(NetCommand::RequestBalance);
        let mut m = Llsd::new_map();
        m.insert("balance", self.world.balance.unwrap_or(0));
        m.insert("known", self.world.balance.is_some());
        m
    }

    /// The status bar's text, for `UI getValue`.
    pub(super) fn borailis_balance_text(&self) -> Llsd {
        match self.world.balance {
            Some(n) => {
                let mut m = Llsd::new_map();
                m.insert("value", format!("L$ {n}"));
                m
            }
            None => error("the balance isn't known yet"),
        }
    }

    /// Whether the balance covers `price`.
    pub(super) fn borailis_afford(&mut self, price: i32) -> Result<(), String> {
        match self.world.balance {
            Some(balance) if price <= balance => Ok(()),
            Some(balance) => Err(format!("L${price} is more than the balance (L${balance})")),
            None => {
                self.send(NetCommand::RequestBalance);
                Err("the balance isn't known yet; try again in a moment".into())
            }
        }
    }

    fn borailis_paid(&mut self, amount: i32, target: &str) -> Llsd {
        self.agent_bridge.money.spend(amount);
        let mut m = Llsd::new_map();
        m.insert("ok", true);
        m.insert("target", target);
        m.insert("spent_this_session", self.agent_bridge.money.spent.min(i32::MAX as i64) as i32);
        m
    }

    pub(super) fn borailis_pay(&mut self, ticket: &Ticket, to: Uuid, amount: i32, desc: String) -> Option<Llsd> {
        if !self.world.rlva_can_pay() {
            return Some(error("paying is restricted (RLVa)"));
        }
        if to == self.world.agent_id {
            return Some(error("that's me"));
        }
        if let Err(e) = self.borailis_afford(amount) {
            return Some(error(e));
        }
        let object = self
            .world
            .objects
            .index_of_uuid(&to)
            .filter(|&i| self.world.objects.get(i).is_some_and(|o| !o.is_avatar()));
        let Some(idx) = object else {
            self.send(NetCommand::PayResident {
                to,
                group: false,
                amount,
                message: desc,
            });
            return Some(self.borailis_paid(amount, "avatar"));
        };
        let Some(target) = menu_target(&self.world, idx, Action::Pay) else {
            return Some(error("that object doesn't accept payment"));
        };
        self.send(NetCommand::RequestPayPrice {
            handle: target.key.region,
            object: target.object,
        });
        let pay = PayObject {
            key: target.key,
            object: target.object,
            amount,
            desc,
        };
        self.agent_bridge.waits.push(ticket.clone(), OFFER_SECS, Wait::Pay(pay));
        None
    }

    pub(super) fn borailis_pay_step(&mut self, pay: &PayObject, landed: &[NetEvent]) -> Step {
        let prices = landed.iter().find_map(|ev| match ev {
            NetEvent::PayPrice { object, default, buttons } if *object == pay.object => Some((*default, buttons)),
            _ => None,
        });
        let Some((default, buttons)) = prices else {
            return Step::Waiting;
        };
        // llSetPayPrice's PAY_HIDE on the free entry: only its buttons
        if default == -1 && !buttons.contains(&pay.amount) {
            let offered: Vec<String> = buttons.iter().filter(|b| **b > 0).map(|b| format!("L${b}")).collect();
            return Step::Done(error(format!("that object only takes: {}", offered.join(", "))));
        }
        if self.borailis_object_key(&pay.object) != Some(pay.key) {
            return Step::Done(error("the object is gone; nothing was paid"));
        }
        if let Err(e) = self.borailis_afford(pay.amount) {
            return Step::Done(error(e));
        }
        self.send(NetCommand::PayObject {
            handle: pay.key.region,
            object: pay.object,
            amount: pay.amount,
            description: pay.desc.clone(),
        });
        Step::Done(self.borailis_paid(pay.amount, "object"))
    }

    pub(super) fn borailis_buy(&mut self, ticket: &Ticket, id: Uuid, price: i32) -> Option<Llsd> {
        if self.world.rlva.has("buy") {
            return Some(error("buying is restricted (RLVa)"));
        }
        let target = self
            .world
            .objects
            .index_of_uuid(&id)
            .and_then(|idx| menu_target(&self.world, idx, Action::Buy));
        let Some(target) = target else {
            return Some(error("no such object in view"));
        };
        let flags = self
            .world
            .objects
            .index_of(&target.key)
            .and_then(|i| self.world.objects.get(i))
            .map_or(0, |o| o.update_flags);
        if !ObjectFacts::from_flags(flags, 0, flags, &[], false, true).buy {
            return Some(error("that object can't be bought (it's mine, or has no owner)"));
        }
        // the offer as it stands now, not as last seen
        self.send(NetCommand::RequestObjectProperties {
            handle: target.key.region,
            object: target.root,
        });
        let buy = Buy {
            root: target.root,
            key: target.key,
            price,
            offer: None,
        };
        self.agent_bridge.waits.push(ticket.clone(), OFFER_SECS, Wait::Buy(buy));
        None
    }

    pub(super) fn borailis_buy_step(&mut self, buy: &mut Buy, landed: &[NetEvent]) -> Step {
        let mut contents = None;
        for ev in landed {
            match ev {
                NetEvent::ObjectProperties(list) => {
                    if let Some(p) = list.iter().find(|p| p.object_id == buy.root) {
                        let first = buy.offer.is_none();
                        buy.offer = Some(Box::new(p.clone()));
                        if first && p.sale_type == SALE_CONTENTS {
                            self.send(NetCommand::RequestTaskInventory {
                                handle: buy.key.region,
                                local_id: buy.key.local_id,
                                object: buy.root,
                            });
                        }
                    }
                }
                NetEvent::TaskInventory { object, result, .. } if *object == buy.root => contents = Some(result),
                _ => {}
            }
        }
        let Some(offer) = &buy.offer else {
            return Step::Waiting;
        };
        if !(1..=SALE_CONTENTS).contains(&offer.sale_type) {
            return Step::Done(error("that object isn't for sale"));
        }
        if offer.sale_price != buy.price {
            return Step::Done(error(format!("its price is L${}, not L${}", offer.sale_price, buy.price)));
        }
        let sale_type = offer.sale_type;
        if sale_type == SALE_CONTENTS {
            match contents {
                None => return Step::Waiting,
                Some(Ok(items)) if items.iter().any(|i| purchase_item(i, self.world.agent_id, SALE_CONTENTS)) => {}
                Some(_) => return Step::Done(error("nothing in it can be bought")),
            }
        }
        if self.borailis_object_key(&buy.root) != Some(buy.key) {
            return Step::Done(error("the object is gone; nothing was bought"));
        }
        if let Err(e) = self.borailis_afford(buy.price) {
            return Step::Done(error(e));
        }
        let inventory = &self.world.inventory;
        let objects = inventory.folders.values().find(|f| !f.library && f.info.type_default == 6);
        let folder = match objects {
            Some(f) if sale_type != SALE_CONTENTS => f.info.id,
            _ => inventory.root,
        };
        if folder.is_nil() {
            return Step::Done(error("the inventory isn't loaded yet"));
        }
        self.send(NetCommand::BuyObject {
            handle: buy.key.region,
            local_id: buy.key.local_id,
            folder,
            sale_type,
            price: buy.price,
            group_id: self.world.groups.active,
        });
        Step::Done(self.borailis_paid(buy.price, "object"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transaction(id: Uuid, source: Uuid, dest: Uuid, success: bool) -> NetEvent {
        NetEvent::MoneyTransaction {
            id,
            success,
            kind: 5001,
            source,
            source_group: false,
            dest,
            dest_group: false,
            amount: 10,
            item: String::new(),
            description: "Gift".into(),
        }
    }

    #[test]
    fn a_transaction_is_reported_once_and_only_when_it_went_through() {
        let (me, other, id) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut m = Money::default();
        m.observe(me, &transaction(id, other, me, true));
        m.observe(me, &transaction(id, other, me, true));
        m.observe(me, &transaction(Uuid::new_v4(), me, other, false));
        m.observe(me, &transaction(Uuid::new_v4(), me, other, true));
        let ways: Vec<bool> = m.pending.iter().map(|t| t.incoming).collect();
        assert_eq!(ways, [true, false]);
    }
}
