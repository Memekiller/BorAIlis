//! People, conversations, places and the avatar's own gestures of body:
//! the rest of `IbashoIM` and `IbashoAgent`, and LLAgent's lesser ops.

use super::*;

/// Where a look goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LookTarget {
    Object(Uuid),
    Position([f32; 3]),
    /// Neither: the look ends.
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacesArgs {
    pub query: String,
    /// LLParcel's category number, -1 any.
    pub category: i8,
    /// The most to include: 13, 21 or 42.
    pub maturity: Option<u8>,
    pub by_name: bool,
    pub start: i32,
    pub limit: usize,
    pub timeout: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorldOp {
    History {
        session: Uuid,
        count: usize,
    },
    MarkRead(Uuid),
    Leave(Uuid),
    Conference {
        ids: Vec<Uuid>,
        message: Option<String>,
    },
    OfferFriendship {
        to: Uuid,
        message: String,
    },
    OfferTeleport {
        ids: Vec<Uuid>,
        message: String,
    },
    RequestTeleport {
        to: Uuid,
        message: String,
    },
    JoinGroup(Uuid),
    LeaveGroup(Uuid),
    /// Nil: no active group.
    ActivateGroup(Uuid),
    SetHome,
    Parcel,
    FindAvatars {
        name: String,
        limit: usize,
        timeout: f32,
    },
    Profile {
        id: Uuid,
        timeout: f32,
    },
    SetProfile {
        about: Option<String>,
        image: Option<Uuid>,
        timeout: f32,
    },
    SetDisplayName {
        name: String,
        timeout: f32,
    },
    FindRegion {
        name: String,
        timeout: f32,
    },
    FindPlaces(PlacesArgs),
    LookAt {
        target: LookTarget,
        kind: u8,
    },
    ResetAxes {
        toward: Option<[f32; 3]>,
    },
    NearbyObjects {
        dist: f32,
    },
    AttachedObjects,
    ScreenPos {
        avatar: Option<Uuid>,
    },
    /// UI call World.EnvSettings: sunrise, noon, sunset, midnight, region.
    Sky(String),
}

/// LLParcel's categories (llparcel.cpp PARCEL_CATEGORY_STRING), by number.
const CATEGORIES: &[(&str, i8)] = &[
    ("any", -1),
    ("linden", 1),
    ("adult", 2),
    ("arts", 3),
    ("store", 4),
    ("educational", 5),
    ("game", 6),
    ("gather", 7),
    ("newcomer", 8),
    ("park", 9),
    ("home", 10),
    ("shopping", 11),
    ("stage", 12),
    ("other", 13),
    ("rental", 14),
];

pub fn category_name(n: i32) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(_, c)| *c as i32 == n && n > 0)
        .map_or("none", |(name, _)| name)
}

/// LOOKAT_TARGET_FOCUS: held until another look or a click replaces it.
const LOOK_FOCUS: f32 = 8.0;

/// An offer's text: Ibasho's default is none, the viewer's own is short.
const OFFER_TEXT: usize = 500;

pub(super) fn parse(pump: &str, op: &str, a: &Llsd) -> Option<ArgResult<WorldOp>> {
    use WorldOp as W;
    Some(match (pump, op) {
        ("IbashoIM", "history") => (|| {
            Ok(W::History {
                session: uuid(a, "session_id")?,
                count: num_or(a, "count", 20.0, 1.0, 1000.0)? as usize,
            })
        })(),
        ("IbashoIM", "markRead") => uuid(a, "session_id").map(W::MarkRead),
        ("IbashoIM", "leave") => uuid(a, "session_id").map(W::Leave),
        ("IbashoIM", "conference") => (|| {
            Ok(W::Conference {
                ids: uuids(a, "ids")?,
                message: optional(a, "message", MAX_TEXT)?.filter(|m| !m.trim().is_empty()),
            })
        })(),
        ("IbashoAgent", "offerFriendship") => (|| {
            Ok(W::OfferFriendship {
                to: uuid(a, "to")?,
                message: optional(a, "message", OFFER_TEXT)?.unwrap_or_default(),
            })
        })(),
        ("IbashoAgent", "offerTeleport") => (|| {
            Ok(W::OfferTeleport {
                ids: if a.has("ids") { uuids(a, "ids")? } else { vec![uuid(a, "to")?] },
                message: optional(a, "message", OFFER_TEXT)?.unwrap_or_default(),
            })
        })(),
        ("IbashoAgent", "requestTeleport") => (|| {
            Ok(W::RequestTeleport {
                to: uuid(a, "to")?,
                message: optional(a, "message", OFFER_TEXT)?.unwrap_or_default(),
            })
        })(),
        ("IbashoAgent", "joinGroup") => uuid(a, "group_id").map(W::JoinGroup),
        ("IbashoAgent", "leaveGroup") => uuid(a, "group_id").map(W::LeaveGroup),
        ("IbashoAgent", "activateGroup") => uuid_or_nil(a, "group_id").map(W::ActivateGroup),
        ("IbashoAgent", "setHome") => Ok(W::SetHome),
        ("IbashoAgent", "parcel") => Ok(W::Parcel),
        ("IbashoAgent", "findAvatars") => (|| {
            Ok(W::FindAvatars {
                name: text(a, "name", 128)?,
                limit: num_or(a, "limit", 20.0, 1.0, 100.0)? as usize,
                timeout: timeout(a, 10.0)?,
            })
        })(),
        ("IbashoAgent", "profile") => (|| {
            Ok(W::Profile {
                id: uuid(a, "id")?,
                timeout: timeout(a, 10.0)?,
            })
        })(),
        ("IbashoAgent", "setProfile") => (|| {
            let about = optional(a, "about", 65_000)?;
            let image = match a.get("image_id") {
                Llsd::Undef => None,
                _ => Some(uuid_or_nil(a, "image_id")?),
            };
            if about.is_none() && image.is_none() {
                return Err("about or image_id is needed".into());
            }
            Ok(W::SetProfile {
                about,
                image,
                timeout: timeout(a, 20.0)?,
            })
        })(),
        ("IbashoAgent", "setDisplayName") => (|| {
            let name = optional(a, "name", 124)?.ok_or("name is needed")?.trim().to_owned();
            if name.chars().count() > 31 {
                return Err("a display name has at most 31 characters".into());
            }
            Ok(W::SetDisplayName {
                name,
                timeout: timeout(a, 30.0)?,
            })
        })(),
        ("IbashoAgent", "findRegion") => (|| {
            Ok(W::FindRegion {
                name: text(a, "name", 64)?.trim().to_owned(),
                timeout: timeout(a, 10.0)?,
            })
        })(),
        ("IbashoAgent", "findPlaces") => places(a).map(W::FindPlaces),
        ("LLAgent", "lookAt") => (|| {
            let target = if a.has("obj_uuid") {
                LookTarget::Object(uuid(a, "obj_uuid")?)
            } else if a.has("position") {
                LookTarget::Position(vec3(a, "position")?)
            } else {
                LookTarget::Nothing
            };
            let kind = num_or(a, "type", LOOK_FOCUS, 0.0, 10.0)?;
            Ok(W::LookAt { target, kind: kind as u8 })
        })(),
        ("LLAgent", "resetAxes") => (|| {
            Ok(W::ResetAxes {
                toward: match a.get("lookat") {
                    Llsd::Undef => None,
                    _ => Some(vec3(a, "lookat")?),
                },
            })
        })(),
        ("LLAgent", "getNearbyObjectsList") => num_or(a, "dist", 64.0, 0.0, 1024.0).map(|dist| W::NearbyObjects { dist }),
        ("LLAgent", "getAttachedObjectsList") => Ok(W::AttachedObjects),
        ("LLAgent", "getAgentScreenPos") => (|| {
            Ok(W::ScreenPos {
                avatar: match a.get("avatar_id") {
                    Llsd::Undef => None,
                    _ => Some(uuid(a, "avatar_id")?),
                },
            })
        })(),
        ("UI", "call") => sky(a),
        _ => return None,
    })
}

/// `UI call`: the menu functions reach files, settings and web pages; only
/// the World > Environment skies pass, as in Ibasho's policy.
fn sky(a: &Llsd) -> ArgResult<WorldOp> {
    let name = text(a, "function", 128)?;
    if name != "World.EnvSettings" {
        return Err("only World.EnvSettings can be called".into());
    }
    let which = text(a, "parameter", 32)?;
    if !["sunrise", "noon", "sunset", "midnight", "region"].contains(&which.as_str()) {
        return Err("the parameter must be sunrise, noon, sunset, midnight or region".into());
    }
    Ok(WorldOp::Sky(which))
}

fn places(a: &Llsd) -> ArgResult<PlacesArgs> {
    let category = match optional(a, "category", 32)? {
        None => -1,
        Some(c) => CATEGORIES
            .iter()
            .find(|(n, _)| *n == c)
            .map(|(_, n)| *n)
            .ok_or("category isn't one of the parcel categories")?,
    };
    let maturity = match optional(a, "maturity", 16)?.as_deref() {
        None => None,
        Some("general") => Some(13),
        Some("moderate") => Some(21),
        Some("adult") => Some(42),
        _ => return Err("maturity must be general, moderate or adult".into()),
    };
    let by_name = match optional(a, "sort", 16)?.as_deref() {
        None | Some("traffic") => false,
        Some("name") => true,
        _ => return Err("sort must be traffic or name".into()),
    };
    Ok(PlacesArgs {
        query: text(a, "query", 256)?,
        category,
        maturity,
        by_name,
        start: num_or(a, "start", 0.0, 0.0, 10_000.0)? as i32,
        limit: num_or(a, "limit", 20.0, 1.0, 100.0)? as usize,
        timeout: timeout(a, 20.0)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::llsd_map;

    fn get(pump: &str, op: &str, a: Llsd) -> ArgResult<WorldOp> {
        parse(pump, op, &a).expect("known op")
    }

    #[test]
    fn only_the_sky_menu_function_passes() {
        let call = |f: &str, p: &str| get("UI", "call", llsd_map! { "function" => f, "parameter" => p });
        assert_eq!(call("World.EnvSettings", "noon"), Ok(WorldOp::Sky("noon".into())));
        assert!(call("World.EnvSettings", "my_environs").is_err());
        assert!(call("File.Quit", "noon").is_err());
        assert!(get("UI", "call", llsd_map! { "function" => "World.EnvSettings" }).is_err());
    }

    #[test]
    fn a_place_search_is_bounded() {
        let ok = get(
            "IbashoAgent",
            "findPlaces",
            llsd_map! { "query" => "robots", "category" => "store", "maturity" => "moderate", "sort" => "name" },
        );
        let Ok(WorldOp::FindPlaces(p)) = ok else {
            panic!("{ok:?}");
        };
        assert_eq!((p.category, p.maturity, p.by_name, p.limit), (4, Some(21), true, 20));
        assert!(get("IbashoAgent", "findPlaces", llsd_map! { "query" => "a", "category" => "casino" }).is_err());
        assert!(get("IbashoAgent", "findPlaces", llsd_map! { "query" => "a", "limit" => 101 }).is_err());
        assert!(get("IbashoAgent", "findPlaces", llsd_map! {}).is_err());
        assert_eq!((category_name(4), category_name(0), category_name(-1)), ("store", "none", "none"));
    }

    #[test]
    fn names_groups_and_profiles() {
        let long = "x".repeat(32);
        assert!(get("IbashoAgent", "setDisplayName", llsd_map! { "name" => long }).is_err());
        assert!(get("IbashoAgent", "setDisplayName", llsd_map! {}).is_err());
        // "" goes back to the username
        assert!(get("IbashoAgent", "setDisplayName", llsd_map! { "name" => "" }).is_ok());
        assert_eq!(
            get("IbashoAgent", "activateGroup", llsd_map! { "group_id" => Uuid::nil() }),
            Ok(WorldOp::ActivateGroup(Uuid::nil()))
        );
        assert!(get("IbashoAgent", "leaveGroup", llsd_map! { "group_id" => Uuid::nil() }).is_err());
        assert!(get("IbashoAgent", "setProfile", llsd_map! {}).is_err());
    }
}
