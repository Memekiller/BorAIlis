//! `IbashoObjects nearby` and `get`: what the object updates tell (the
//! viewer hands it in as [`ObjectView`]s), plus names, owners, permissions
//! and sale info, which only RequestObjectPropertiesFamily brings. As in
//! Ibasho, the family requests are throttled to 20 a second and their
//! answers kept for five minutes; a query answers once its objects' answers
//! are in or its timeout passed.

use crate::events::vec3;
use crate::request::Ticket;
use aurora_llsd::Llsd;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Ibasho: 20 requests a second, answers kept five minutes.
pub const REQUESTS_PER_SEC: f32 = 20.0;
pub const KEEP: Duration = Duration::from_secs(300);
/// A request not answered in this long may be asked again.
const ASK_AGAIN: Duration = Duration::from_secs(3);

/// Object flags of the updates (LLViewerObject's FLAGS_*), by Ibasho's
/// names.
pub const FLAG_NAMES: &[(u32, &str)] = &[
    (1 << 7, "touch"),
    (1 << 9, "pay"),
    (1 << 6, "scripted"),
    (1 << 5, "mine"),
    (1 << 2, "mod"),
    (1 << 3, "copy"),
    (1 << 8, "move"),
    (1 << 10, "phantom"),
    (1 << 0, "physics"),
    (1 << 29, "temp"),
    (1 << 16, "drop"),
];

/// The click actions (CLICK_ACTION_*), by the names Ibasho uses.
pub fn click_action_name(a: u8) -> &'static str {
    match a {
        1 => "sit",
        2 => "buy",
        3 => "pay",
        4 => "open",
        5 => "play",
        6 => "open_media",
        7 => "zoom",
        8 => "disabled",
        9 => "ignore",
        _ => "touch",
    }
}

/// What the object updates tell, as the viewer sees it now.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectView {
    pub id: Uuid,
    pub local_id: u32,
    /// Region coordinates in the agent's region (may lie outside 0..256
    /// for a neighbour's object).
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub dist: f32,
    pub shape: &'static str,
    pub prims: u32,
    /// Who sits on it.
    pub seated: Vec<Uuid>,
    pub text: String,
    pub text_color: [u8; 4],
    pub flags: u32,
    pub click_action: u8,
    /// The avatar it is worn by, and where.
    pub attached_to: Option<Uuid>,
    pub attach_point: u8,
    pub hud: bool,
    pub owner_id: Uuid,
}

/// RequestObjectPropertiesFamily's answer, as Ibasho reports it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Props {
    pub name: String,
    pub desc: String,
    pub owner_id: Uuid,
    pub group_id: Uuid,
    pub last_owner_id: Uuid,
    /// base, owner, group, everyone, next
    pub perms: [u32; 5],
    pub sale_type: u8,
    pub sale_price: i32,
    pub full: Option<FullProps>,
}

/// What only a selected object's properties tell (`get`'s `full`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FullProps {
    pub creator_id: Uuid,
    /// Unix seconds.
    pub created: i64,
    pub touch_name: String,
    pub sit_name: String,
}

/// PERM_* as Ibasho's letters: M C T V (modify, copy, transfer, move).
pub fn perm_letters(mask: u32) -> String {
    let mut s = String::new();
    for (bit, c) in [(1 << 14, 'M'), (1 << 15, 'C'), (1 << 13, 'T'), (1 << 19, 'V')] {
        if mask & bit != 0 {
            s.push(c);
        }
    }
    s
}

pub fn sale_type_name(t: u8) -> &'static str {
    match t {
        1 => "original",
        2 => "copy",
        3 => "contents",
        _ => "not",
    }
}

impl ObjectView {
    pub fn to_llsd(&self, props: Option<&Props>) -> Llsd {
        let mut m = Llsd::new_map();
        m.insert("id", self.id);
        m.insert("local_id", self.local_id);
        m.insert("pos", vec3(self.pos));
        m.insert("rot", Llsd::Array(self.rot.iter().map(|c| Llsd::Real(*c as f64)).collect()));
        m.insert("scale", vec3(self.scale));
        m.insert("dist", self.dist as f64);
        m.insert("shape", self.shape);
        m.insert("prims", self.prims);
        if !self.seated.is_empty() {
            m.insert("seated", Llsd::Array(self.seated.iter().map(|id| Llsd::Uuid(*id)).collect()));
        }
        m.insert("text", self.text.clone());
        m.insert(
            "text_color",
            Llsd::Array(self.text_color.iter().map(|c| Llsd::Real(*c as f64 / 255.0)).collect()),
        );
        let flags: Vec<Llsd> = FLAG_NAMES
            .iter()
            .filter(|(bit, _)| self.flags & bit != 0)
            .map(|(_, n)| Llsd::from(*n))
            .collect();
        m.insert("flags", Llsd::Array(flags));
        // the default (a plain touch) is left out, as Ibasho's viewer does
        if self.click_action != 0 {
            m.insert("click_action", click_action_name(self.click_action));
        }
        if let Some(a) = self.attached_to {
            m.insert("attached_to", a);
            m.insert("attach_point", self.attach_point as i32);
            m.insert("hud", self.hud);
        }
        m.insert("owner_id", self.owner_id);
        if let Some(p) = props {
            m.insert("name", p.name.clone());
            m.insert("desc", p.desc.clone());
            m.insert("owner_id", p.owner_id);
            m.insert("group_id", p.group_id);
            m.insert("last_owner_id", p.last_owner_id);
            let mut perms = Llsd::new_map();
            for (k, v) in ["base", "owner", "group", "everyone", "next"].iter().zip(p.perms) {
                perms.insert(*k, perm_letters(v));
            }
            m.insert("perms", perms);
            if let Some(f) = &p.full {
                m.insert("creator_id", f.creator_id);
                m.insert("created", f.created as i32);
                if !f.touch_name.is_empty() {
                    m.insert("touch_name", f.touch_name.clone());
                }
                if !f.sit_name.is_empty() {
                    m.insert("sit_name", f.sit_name.clone());
                }
            }
            // only an object that is for sale says so
            if p.sale_type != 0 {
                let mut sale = Llsd::new_map();
                sale.insert("type", sale_type_name(p.sale_type));
                sale.insert("price", p.sale_price);
                m.insert("sale", sale);
            }
        }
        m
    }

    /// Ibasho's `query`: in the name, description or hover text.
    pub fn matches(&self, query: &str, props: Option<&Props>) -> bool {
        let q = query.to_lowercase();
        self.text.to_lowercase().contains(&q)
            || props.is_some_and(|p| p.name.to_lowercase().contains(&q) || p.desc.to_lowercase().contains(&q))
    }
}

/// The family answers, and the throttle on asking.
pub struct PropCache {
    answers: HashMap<Uuid, (Instant, Props)>,
    asked: HashMap<Uuid, Instant>,
    tokens: f32,
    refilled: Instant,
}

impl PropCache {
    pub fn new(now: Instant) -> PropCache {
        PropCache {
            answers: HashMap::new(),
            asked: HashMap::new(),
            tokens: REQUESTS_PER_SEC,
            refilled: now,
        }
    }

    pub fn get(&self, id: &Uuid, now: Instant) -> Option<&Props> {
        self.answers
            .get(id)
            .filter(|(at, _)| now.saturating_duration_since(*at) < KEEP)
            .map(|(_, p)| p)
    }

    /// A family answer after a full one keeps what only the full one told.
    pub fn put(&mut self, id: Uuid, mut props: Props, now: Instant) {
        self.asked.remove(&id);
        if props.full.is_none() {
            props.full = self.answers.get(&id).and_then(|(_, p)| p.full.clone());
        }
        self.answers.insert(id, (now, props));
        if self.answers.len() > 4096 {
            self.answers.retain(|_, (at, _)| now.saturating_duration_since(*at) < KEEP);
        }
    }

    /// Which of `wanted` to ask the region for now, within the throttle.
    pub fn to_ask(&mut self, wanted: &[Uuid], now: Instant) -> Vec<Uuid> {
        let dt = now.saturating_duration_since(self.refilled).as_secs_f32();
        self.tokens = (self.tokens + dt * REQUESTS_PER_SEC).min(REQUESTS_PER_SEC);
        self.refilled = now;
        let mut out = Vec::new();
        for id in wanted {
            if self.tokens < 1.0 {
                break;
            }
            if self.get(id, now).is_some() {
                continue;
            }
            if self.asked.get(id).is_some_and(|at| now.saturating_duration_since(*at) < ASK_AGAIN) {
                continue;
            }
            self.asked.insert(*id, now);
            self.tokens -= 1.0;
            out.push(*id);
        }
        out
    }
}

/// A `nearby` or `get` waiting for its family answers.
#[derive(Debug, Clone)]
pub struct PendingQuery {
    pub ticket: Ticket,
    /// The objects to describe, nearest first for `nearby`.
    pub ids: Vec<Uuid>,
    /// `get`'s ids that weren't in view.
    pub missing: Vec<Uuid>,
    pub fetch: bool,
    pub deadline: Instant,
    pub nearby: bool,
    pub query: Option<String>,
    pub limit: usize,
    /// `get`'s `children`: each linkset's prims with it.
    pub children: bool,
    /// `get`'s `full`: what only a selected object tells.
    pub full: bool,
    /// Selected for that, to let go of once answered.
    pub selected: Vec<Uuid>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_throttle_lets_20_a_second_and_never_asks_twice_quickly() {
        let t0 = Instant::now();
        let mut c = PropCache::new(t0);
        let ids: Vec<Uuid> = (0..50).map(|_| Uuid::new_v4()).collect();
        let first = c.to_ask(&ids, t0);
        assert_eq!(first.len(), 20);
        assert!(c.to_ask(&first, t0).is_empty());
        let later = c.to_ask(&ids, t0 + Duration::from_millis(500));
        assert_eq!(later.len(), 10);
        assert!(later.iter().all(|id| !first.contains(id)));
        c.put(ids[0], Props::default(), t0);
        assert!(c.get(&ids[0], t0 + Duration::from_secs(299)).is_some());
        assert!(c.get(&ids[0], t0 + Duration::from_secs(301)).is_none());
    }

    #[test]
    fn views_carry_ibashos_names() {
        let v = ObjectView {
            id: Uuid::nil(),
            local_id: 7,
            pos: [1.0, 2.0, 3.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            dist: 2.0,
            shape: "box",
            prims: 1,
            seated: Vec::new(),
            text: "Sale".into(),
            text_color: [255, 255, 255, 255],
            flags: (1 << 7) | (1 << 9),
            click_action: 1,
            attached_to: None,
            attach_point: 0,
            hud: false,
            owner_id: Uuid::nil(),
        };
        let m = v.to_llsd(None);
        assert_eq!(m.get("flags").as_array(), &[Llsd::from("touch"), Llsd::from("pay")]);
        assert_eq!(m.get("click_action"), &Llsd::from("sit"));
        assert!(!m.has("name"));
        let p = Props {
            name: "Chair".into(),
            perms: [(1 << 14) | (1 << 15), 0, 0, 0, 1 << 13],
            sale_type: 2,
            sale_price: 10,
            ..Default::default()
        };
        let m = v.to_llsd(Some(&p));
        assert_eq!(m.get("perms").get("base"), &Llsd::from("MC"));
        assert_eq!(m.get("perms").get("next"), &Llsd::from("T"));
        assert_eq!(m.get("sale").get("type"), &Llsd::from("copy"));
        let not_for_sale = Props { sale_type: 0, ..p.clone() };
        assert!(!v.to_llsd(Some(&not_for_sale)).has("sale"));
        let plain_touch = ObjectView {
            click_action: 0,
            ..v.clone()
        };
        assert!(!plain_touch.to_llsd(None).has("click_action"));
        assert!(v.matches("chai", Some(&p)) && v.matches("SALE", None) && !v.matches("table", Some(&p)));
    }
}
