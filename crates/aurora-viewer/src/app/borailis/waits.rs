//! Ops whose answer comes from the grid: each waits here, sees what the
//! network brought (`observe`), and is answered once its own answer is in or
//! its time runs out.

use super::super::App;
use aurora_net::NetEvent;
use aurora_net::land::LandEvent;
use borailis_bridge::Llsd;
use borailis_bridge::request::{Ticket, error};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// What an op waits for.
pub(super) enum Wait {
    Names(Vec<Uuid>),
    Conference {
        temp: Uuid,
        message: Option<String>,
    },
    Avatars {
        query: String,
        limit: usize,
    },
    Profile(Uuid),
    ProfileSaved(super::social::ProfileSave),
    DisplayName,
    Region(super::places::RegionSearch),
    Places(super::places::PlaceSearch),
    Notecard {
        item: Uuid,
    },
    /// An animation's asset.
    Animation(Uuid),
    Listing(super::items::Listing),
    Wearables(super::wearables::Worn),
    NewWearable(super::wearables::NewWearable),
    WearableEdit(super::wearables::Edit),
    WearableSave {
        item: Uuid,
        request: Uuid,
    },
    Pay(super::money::PayObject),
    Buy(super::money::Buy),
    NewObject(super::build::NewObject),
    Link(super::build::Link),
    Encoding(super::uploads::Encoding),
    MeshQuote(super::uploads::MeshQuote),
    Uploaded(super::uploads::Sent),
    Approach(super::approach::Approach),
    Arrival(super::approach::Arrival),
}

pub(super) struct Pending {
    ticket: Ticket,
    asked: Instant,
    deadline: Instant,
    wait: Wait,
}

/// How a wait stands this frame.
pub(super) enum Step {
    Waiting,
    Done(Llsd),
    /// The next thing the same request waits for, and for how long.
    Next(Wait, f32),
}

#[derive(Default)]
pub(super) struct Waits {
    pending: Vec<Pending>,
    /// What came in since the last frame, kept only while something waits.
    landed: Vec<NetEvent>,
}

impl Waits {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.landed.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn push(&mut self, ticket: Ticket, timeout: f32, wait: Wait) {
        let now = Instant::now();
        self.pending.push(Pending {
            ticket,
            asked: now,
            deadline: now + Duration::from_secs_f32(timeout),
            wait,
        });
    }

    /// The observer's side: a copy of the events an op may wait for.
    pub fn observe(&mut self, ev: &NetEvent) {
        if self.pending.is_empty() {
            return;
        }
        let wanted = matches!(
            ev,
            NetEvent::SessionStarted { .. }
                | NetEvent::Land(LandEvent::AvatarSearch { .. })
                | NetEvent::AvatarProfile(_)
                | NetEvent::ProfileSaveFailed { .. }
                | NetEvent::SetDisplayNameReply { .. }
                | NetEvent::MapBlocks { .. }
                | NetEvent::DirReply(_)
                | NetEvent::ParcelInfo(_)
                | NetEvent::InventoryPreview { .. }
                | NetEvent::InventoryCreated(_)
                | NetEvent::WearableSaved { .. }
                | NetEvent::PayPrice { .. }
                | NetEvent::ObjectProperties(_)
                | NetEvent::TaskInventory { .. }
                | NetEvent::MeshQuoted { .. }
                | NetEvent::AssetUploaded { .. }
        );
        if wanted {
            self.landed.push(ev.clone());
        }
    }
}

impl App {
    /// Answer the ops whose answer is in, and those whose time ran out.
    pub(super) fn borailis_waits(&mut self) {
        let landed = std::mem::take(&mut self.agent_bridge.waits.landed);
        let pending = std::mem::take(&mut self.agent_bridge.waits.pending);
        let now = Instant::now();
        let mut keep = Vec::new();
        for mut p in pending {
            let step = self.borailis_step(&mut p.wait, &landed, now.duration_since(p.asked));
            match step {
                Step::Done(body) => self.borailis_answer(&p.ticket, body),
                Step::Next(wait, secs) => keep.push(Pending {
                    wait,
                    deadline: now + Duration::from_secs_f32(secs),
                    ..p
                }),
                Step::Waiting if now >= p.deadline => {
                    let body = self.borailis_out_of_time(p.wait);
                    self.borailis_answer(&p.ticket, body);
                }
                Step::Waiting => keep.push(p),
            }
        }
        // a step may have added some
        keep.append(&mut self.agent_bridge.waits.pending);
        self.agent_bridge.waits.pending = keep;
    }

    fn borailis_step(&mut self, wait: &mut Wait, landed: &[NetEvent], waited: Duration) -> Step {
        match wait {
            Wait::Names(ids) => {
                if ids.iter().all(|id| self.borailis_name(id).is_some()) {
                    Step::Done(self.borailis_known_names(ids))
                } else {
                    Step::Waiting
                }
            }
            Wait::Conference { temp, message } => self.borailis_conference_step(*temp, message, landed),
            Wait::Avatars { query, limit } => super::social::avatars_step(query, *limit, landed),
            Wait::Profile(id) => self.borailis_profile_step(*id, landed),
            Wait::ProfileSaved(save) => self.borailis_profile_saved_step(save, landed, waited),
            Wait::DisplayName => self.borailis_display_name_step(landed),
            Wait::Region(search) => self.borailis_region_step(search, landed, waited),
            Wait::Places(search) => self.borailis_places_step(search, landed),
            Wait::Notecard { item } => self.borailis_notecard_step(*item, landed),
            Wait::NewWearable(new) => self.borailis_new_wearable_step(new, landed),
            Wait::Animation(asset) => self.borailis_animation_step(*asset),
            Wait::Listing(what) => self.borailis_listing_step(what),
            Wait::Wearables(worn) => self.borailis_wearables_step(worn, landed),
            Wait::WearableEdit(edit) => self.borailis_edit_step(edit),
            Wait::WearableSave { item, request } => self.borailis_saved_step(*item, *request, landed),
            Wait::Pay(pay) => self.borailis_pay_step(pay, landed),
            Wait::Buy(buy) => self.borailis_buy_step(buy, landed),
            Wait::NewObject(new) => self.borailis_new_object_step(new),
            Wait::Link(link) => self.borailis_link_step(link),
            Wait::Encoding(job) => self.borailis_encoding_step(job),
            Wait::MeshQuote(quote) => self.borailis_mesh_quote_step(quote, landed),
            Wait::Uploaded(sent) => self.borailis_uploaded_step(sent, landed),
            Wait::Approach(to) => self.borailis_approach_step(to, waited),
            Wait::Arrival(walk) => self.borailis_arrival_step(walk),
        }
    }

    /// The time asked for is over: what is known, or that nothing came.
    fn borailis_out_of_time(&mut self, wait: Wait) -> Llsd {
        match wait {
            Wait::Names(ids) => self.borailis_known_names(&ids),
            Wait::Region(search) => self.borailis_region_missing(&search),
            Wait::Places(search) => search.reply(),
            Wait::Conference { .. } => error("the server didn't start the conference in time"),
            Wait::Avatars { .. } => error("the people search didn't answer in time"),
            Wait::Profile(_) => error("no profile came in time"),
            Wait::ProfileSaved(_) => error("the grid didn't confirm the profile in time"),
            Wait::DisplayName => error("the grid didn't answer the display name change in time"),
            Wait::Notecard { .. } => error("the notecard didn't arrive in time"),
            Wait::Animation(_) => error("the animation didn't arrive in time"),
            Wait::Listing(what) => self.borailis_listed(&what, false),
            Wait::Wearables(worn) => self.borailis_worn_list(&worn),
            Wait::NewWearable(_) => error("the new wearable didn't arrive in time"),
            Wait::WearableEdit(_) => {
                self.wearable_ui.close(&mut self.world);
                error("the wearable didn't load in time")
            }
            Wait::Pay(_) => error("the object didn't tell its prices in time; nothing was paid"),
            Wait::Buy(_) => error("the object didn't tell its offer in time; nothing was bought"),
            Wait::NewObject(_) => error("no new object came in time: is building allowed here, and is there room on the parcel?"),
            Wait::Link(link) => self.borailis_link_late(link),
            Wait::Encoding(_) => error("the file wasn't ready in time; nothing was uploaded"),
            Wait::MeshQuote(quote) => {
                // its fee request may still wait for its turn
                self.send(aurora_net::NetCommand::DiscardMeshQuote(quote.request));
                error("the grid didn't tell the model's fee in time; nothing was uploaded")
            }
            Wait::Uploaded(_) => error("the grid didn't confirm the upload in time: look in the inventory before trying again"),
            // (it ends by itself, `Approach::args.timeout`)
            Wait::Approach(_) => error("the names around didn't arrive in time"),
            Wait::Arrival(walk) => self.borailis_arrived(&walk, true),
            Wait::WearableSave { .. } => error("the grid didn't confirm the save in time"),
        }
    }
}
