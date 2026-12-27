//! `WorldOp`: people, conversations, places and the body, each to its own
//! function (social.rs, places.rs).

use super::super::App;
use aurora_net::NetCommand;
use borailis_bridge::Llsd;
use borailis_bridge::ops::world::WorldOp;
use borailis_bridge::request::Ticket;

impl App {
    /// `None`: it answers later, by its ticket.
    pub(super) fn borailis_world_op(&mut self, ticket: &Ticket, op: WorldOp) -> Option<Llsd> {
        let t = || ticket.clone();
        Some(match op {
            WorldOp::History { session, count } => self.borailis_history(session, count),
            WorldOp::MarkRead(id) => self.borailis_mark_read(id),
            WorldOp::Leave(id) => self.borailis_leave(id),
            WorldOp::Conference { ids, message } => {
                self.borailis_conference(t(), ids, message);
                return None;
            }
            WorldOp::OfferFriendship { to, message } => self.borailis_offer_friendship(to, message),
            WorldOp::OfferTeleport { ids, message } => self.borailis_offer_teleport(ids, &message),
            WorldOp::RequestTeleport { to, message } => self.borailis_request_teleport(to, message),
            WorldOp::JoinGroup(id) => self.borailis_group(NetCommand::JoinGroup(id)),
            WorldOp::LeaveGroup(id) => self.borailis_group(NetCommand::LeaveGroup(id)),
            WorldOp::ActivateGroup(id) => self.borailis_group(NetCommand::ActivateGroup(id)),
            WorldOp::SetHome => self.borailis_set_home(),
            WorldOp::Parcel => self.borailis_parcel(),
            WorldOp::FindAvatars { name, limit, timeout } => {
                self.borailis_find_avatars(t(), name, limit, timeout);
                return None;
            }
            WorldOp::Profile { id, timeout } => {
                self.borailis_profile(t(), id, timeout);
                return None;
            }
            WorldOp::SetProfile { about, image, timeout } => {
                self.borailis_set_profile(t(), about, image, timeout);
                return None;
            }
            WorldOp::SetDisplayName { name, timeout } => {
                self.borailis_set_display_name(t(), name, timeout);
                return None;
            }
            WorldOp::FindRegion { name, timeout } => {
                self.borailis_find_region(t(), name, timeout);
                return None;
            }
            WorldOp::FindPlaces(args) => {
                self.borailis_find_places(t(), args);
                return None;
            }
            WorldOp::LookAt { target, kind } => self.borailis_look_at(target, kind),
            WorldOp::ResetAxes { toward } => self.borailis_reset_axes(toward),
            WorldOp::NearbyObjects { dist } => self.borailis_nearby_objects(dist),
            WorldOp::AttachedObjects => self.borailis_attached_objects(),
            WorldOp::ScreenPos { avatar } => self.borailis_screen_pos(avatar),
            WorldOp::Sky(which) => self.borailis_sky(&which),
        })
    }
}
