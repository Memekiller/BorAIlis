// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] llcommon/llassettype.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llinventorylistener.cpp
//     Copyright (C) 2024, Linden Research, Inc.
//     originally LGPL 2.1 only
//   [Firestorm] newview/llappearancelistener.cpp
//     Copyright (C) 2024, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The inventory, outfits, attachments, wearables, gestures and animations:
//! LLInventory, LLAppearance, LLGesture and `IbashoAgent`'s attachment and
//! wearable ops.

use super::*;

/// Which links a listing keeps (LLFilteredCollector's filter_links).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    Include,
    Exclude,
    Only,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Collect {
    pub folder: Uuid,
    pub name: String,
    pub desc: String,
    /// An asset type's name (LLAssetType); empty: any.
    pub kind: String,
    pub links: Links,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Point {
    Number(u8),
    Name(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateWearable {
    pub kind: u8,
    pub name: Option<String>,
    pub desc: Option<String>,
    pub folder: Option<Uuid>,
    pub wear: bool,
    pub replace: bool,
    pub timeout: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditWearable {
    pub item: Uuid,
    /// Slot (its name, its first part or its index) to texture.
    pub textures: Vec<(String, Uuid)>,
    pub color: Option<[f32; 3]>,
    /// Visual parameter, by name or id, to weight.
    pub params: Vec<(String, f32)>,
    pub name: Option<String>,
    pub save: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ItemOp {
    Info(Vec<Uuid>),
    FolderTypes,
    AssetTypes,
    BasicFolder(String),
    Children(Uuid),
    Collect(Collect),
    Give {
        to: Uuid,
        id: Uuid,
    },
    ReadNotecard {
        item: Uuid,
        timeout: f32,
    },
    Attach {
        item: Uuid,
        point: Option<Point>,
        replace: bool,
    },
    /// An inventory item or a worn object.
    Detach(Uuid),
    AttachPoints,
    WearOutfit {
        folder: Result<Uuid, String>,
        append: bool,
    },
    WearItems {
        items: Vec<Uuid>,
        replace: bool,
    },
    TakeOff(Vec<Uuid>),
    Outfits,
    OutfitItems(Uuid),
    Gestures,
    GesturePlaying(Uuid),
    GestureStart(Uuid),
    GestureStop(Uuid),
    PlayAnimation {
        item: Uuid,
        in_world: bool,
    },
    StopAnimation(Uuid),
    AnimationInfo(Uuid),
    Rebake,
    Wearables,
    CreateWearable(CreateWearable),
    EditWearable(EditWearable),
}

/// LLWearableType's names, by number.
pub const WEARABLES: &[&str] = &[
    "shape",
    "skin",
    "hair",
    "eyes",
    "shirt",
    "pants",
    "shoes",
    "socks",
    "jacket",
    "gloves",
    "undershirt",
    "underpants",
    "skirt",
    "alpha",
    "tattoo",
    "physics",
    "universal",
];

pub fn wearable_name(kind: u8) -> &'static str {
    WEARABLES.get(kind as usize).copied().unwrap_or("invalid")
}

/// LLAssetType::lookup's names (llassettype.cpp), by number.
pub const ASSET_TYPES: &[(&str, i32)] = &[
    ("texture", 0),
    ("sound", 1),
    ("callcard", 2),
    ("landmark", 3),
    ("script", 4),
    ("clothing", 5),
    ("object", 6),
    ("notecard", 7),
    ("category", 8),
    ("lsltext", 10),
    ("lslbyte", 11),
    ("txtr_tga", 12),
    ("bodypart", 13),
    ("snd_wav", 17),
    ("img_tga", 18),
    ("jpeg", 19),
    ("animatn", 20),
    ("gesture", 21),
    ("simstate", 22),
    ("link", 24),
    ("link_f", 25),
    ("widget", 40),
    ("person", 45),
    ("mesh", 49),
    ("settings", 56),
    ("material", 57),
];

/// LLFolderType's names (llfoldertype.cpp), by number.
pub const FOLDER_TYPES: &[(&str, i32)] = &[
    ("texture", 0),
    ("sound", 1),
    ("callcard", 2),
    ("landmark", 3),
    ("clothing", 5),
    ("object", 6),
    ("notecard", 7),
    ("root_inv", 8),
    ("lsltext", 10),
    ("bodypart", 13),
    ("trash", 14),
    ("snapshot", 15),
    ("lstndfnd", 16),
    ("animatn", 20),
    ("gesture", 21),
    ("favorite", 23),
    ("current", 46),
    ("outfit", 47),
    ("my_otfts", 48),
    ("mesh", 49),
    ("inbox", 50),
    ("outbox", 51),
    ("basic_rt", 52),
    ("merchant", 53),
    ("stock", 54),
    ("version", 55),
    ("settings", 56),
    ("material", 57),
];

pub(super) fn parse(pump: &str, op: &str, a: &Llsd) -> Option<ArgResult<ItemOp>> {
    use ItemOp as I;
    Some(match (pump, op) {
        ("LLInventory", "getItemsInfo") => one_or_more(a, "item_ids").map(I::Info),
        ("LLInventory", "getFolderTypeNames") => Ok(I::FolderTypes),
        ("LLInventory", "getAssetTypeNames") => Ok(I::AssetTypes),
        ("LLInventory", "getBasicFolderID") => text(a, "ft_name", 32).map(I::BasicFolder),
        ("LLInventory", "getDirectDescendants") => uuid(a, "folder_id").map(I::Children),
        ("LLInventory", "collectDescendantsIf") => collect(a).map(I::Collect),
        ("IbashoAgent", "give") => (|| {
            let id = match (a.has("item_id"), a.has("folder_id")) {
                (true, false) => uuid(a, "item_id")?,
                (false, true) => uuid(a, "folder_id")?,
                _ => return Err("give one of item_id or folder_id".into()),
            };
            Ok(I::Give { to: uuid(a, "to")?, id })
        })(),
        ("IbashoAgent", "readNotecard") => (|| {
            Ok(I::ReadNotecard {
                item: uuid(a, "item_id")?,
                timeout: timeout(a, 20.0)?,
            })
        })(),
        ("IbashoAgent", "attach") => (|| {
            let point = match a.get("point") {
                Llsd::Undef => None,
                Llsd::String(s) if s.trim().is_empty() => None,
                Llsd::String(s) if s.len() <= 64 => Some(match s.trim().parse::<u8>() {
                    Ok(n) => Point::Number(n),
                    Err(_) => Point::Name(s.trim().to_owned()),
                }),
                _ => Some(Point::Number(num_or(a, "point", 0.0, 0.0, 55.0)? as u8)),
            };
            Ok(I::Attach {
                item: uuid(a, "item_id")?,
                point,
                replace: flag(a, "replace", false)?,
            })
        })(),
        ("IbashoAgent", "detach") => if a.has("item_id") {
            uuid(a, "item_id")
        } else {
            uuid(a, "object_id")
        }
        .map(I::Detach),
        ("IbashoAgent", "attachPoints") => Ok(I::AttachPoints),
        ("LLAppearance", "wearOutfit") => (|| {
            Ok(I::WearOutfit {
                folder: if a.has("folder_id") {
                    Ok(uuid(a, "folder_id")?)
                } else {
                    Err(text(a, "folder_name", 128)?)
                },
                append: flag(a, "append", false)?,
            })
        })(),
        ("LLAppearance", "wearItems") => (|| {
            Ok(I::WearItems {
                items: one_or_more(a, "items_id")?,
                replace: flag(a, "replace", false)?,
            })
        })(),
        ("LLAppearance", "detachItems") => one_or_more(a, "items_id").map(I::TakeOff),
        ("LLAppearance", "getOutfitsList") => Ok(I::Outfits),
        ("LLAppearance", "getOutfitItems") => uuid(a, "outfit_id").map(I::OutfitItems),
        ("LLGesture", "getActiveGestures") => Ok(I::Gestures),
        ("LLGesture", "isGesturePlaying") => uuid(a, "id").map(I::GesturePlaying),
        ("LLGesture", "startGesture") => uuid(a, "id").map(I::GestureStart),
        ("LLGesture", "stopGesture") => uuid(a, "id").map(I::GestureStop),
        ("LLAgent", "playAnimation") => (|| {
            Ok(I::PlayAnimation {
                item: uuid(a, "item_id")?,
                in_world: flag(a, "inworld", false)?,
            })
        })(),
        ("LLAgent", "stopAnimation") => uuid(a, "item_id").map(I::StopAnimation),
        ("LLAgent", "getAnimationInfo") => uuid(a, "item_id").map(I::AnimationInfo),
        ("IbashoAgent", "rebake") => Ok(I::Rebake),
        ("IbashoAgent", "wearables") => Ok(I::Wearables),
        ("IbashoAgent", "createWearable") => create(a).map(I::CreateWearable),
        ("IbashoAgent", "editWearable") => edit(a).map(I::EditWearable),
        _ => return None,
    })
}

/// A list of ids, or one alone (the stock listeners take both).
fn one_or_more(a: &Llsd, key: &str) -> ArgResult<Vec<Uuid>> {
    match a.get(key) {
        Llsd::Array(_) | Llsd::Undef => uuids(a, key),
        _ => Ok(vec![uuid(a, key)?]),
    }
}

fn collect(a: &Llsd) -> ArgResult<Collect> {
    let kind = optional(a, "type", 32)?.unwrap_or_default();
    if !kind.is_empty() && !ASSET_TYPES.iter().any(|(n, _)| *n == kind) {
        return Err("type isn't an asset type's name (getAssetTypeNames)".into());
    }
    Ok(Collect {
        folder: uuid(a, "folder_id")?,
        name: optional(a, "name", 256)?.unwrap_or_default(),
        desc: optional(a, "desc", 256)?.unwrap_or_default(),
        kind,
        links: match optional(a, "filter_links", 32)?.as_deref() {
            Some("EXCLUDE_LINKS") => Links::Exclude,
            Some("ONLY_LINKS") => Links::Only,
            None | Some("INCLUDE_LINKS") => Links::Include,
            _ => return Err("filter_links must be INCLUDE_LINKS, EXCLUDE_LINKS or ONLY_LINKS".into()),
        },
        limit: num_or(a, "limit", 100_000.0, 1.0, 1_000_000.0)? as usize,
    })
}

fn create(a: &Llsd) -> ArgResult<CreateWearable> {
    let kind = text(a, "type", 32)?;
    let kind = WEARABLES
        .iter()
        .position(|w| *w == kind)
        .ok_or_else(|| format!("type must be one of: {}", WEARABLES.join(" ")))?;
    Ok(CreateWearable {
        kind: kind as u8,
        name: optional(a, "name", 63)?.filter(|n| !n.trim().is_empty()),
        desc: optional(a, "desc", 127)?,
        folder: match a.get("folder_id") {
            Llsd::Undef => None,
            _ => Some(uuid(a, "folder_id")?),
        },
        wear: flag(a, "wear", true)?,
        replace: flag(a, "replace", false)?,
        timeout: timeout(a, 30.0)?,
    })
}

fn edit(a: &Llsd) -> ArgResult<EditWearable> {
    let mut textures = Vec::new();
    match a.get("textures") {
        Llsd::Undef => {}
        Llsd::Map(m) if m.len() <= 64 => {
            for slot in m.keys() {
                textures.push((slot.to_string(), uuid_or_nil(a.get("textures"), slot)?));
            }
        }
        _ => return Err("textures must be a map of slots to texture ids".into()),
    }
    if a.has("slot") {
        let slot = match a.get("slot") {
            Llsd::Integer(n) => n.to_string(),
            _ => text(a, "slot", 64)?,
        };
        textures.push((slot, uuid_or_nil(a, "texture_id")?));
    }
    let mut params = Vec::new();
    match a.get("params") {
        Llsd::Undef => {}
        Llsd::Map(m) if m.len() <= 512 => {
            for key in m.keys() {
                params.push((key.to_string(), num(a.get("params"), key)?));
            }
        }
        _ => return Err("params must be a map of parameters to weights".into()),
    }
    let color = match a.get("color") {
        Llsd::Undef => None,
        _ => Some(vec3(a, "color")?.map(|c| c.clamp(0.0, 1.0))),
    };
    let name = optional(a, "name", 63)?.filter(|n| !n.trim().is_empty());
    if textures.is_empty() && params.is_empty() && color.is_none() && name.is_none() {
        return Err("nothing to change: give textures, color, params or name".into());
    }
    Ok(EditWearable {
        item: uuid(a, "item_id")?,
        textures,
        color,
        params,
        name,
        save: flag(a, "save", true)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::llsd_map;

    fn get(pump: &str, op: &str, a: Llsd) -> ArgResult<ItemOp> {
        parse(pump, op, &a).expect("known op")
    }

    #[test]
    fn a_point_by_number_name_or_none() {
        let id = Uuid::from_u128(7);
        let point = |p: Llsd| match get("IbashoAgent", "attach", llsd_map! { "item_id" => id, "point" => p }) {
            Ok(ItemOp::Attach { point, .. }) => Ok(point),
            Ok(o) => panic!("{o:?}"),
            Err(e) => Err(e),
        };
        assert_eq!(point(Llsd::from("Right Hand")), Ok(Some(Point::Name("Right Hand".into()))));
        assert_eq!(point(Llsd::from("6")), Ok(Some(Point::Number(6))));
        assert_eq!(point(Llsd::Integer(6)), Ok(Some(Point::Number(6))));
        assert_eq!(point(Llsd::Undef), Ok(None));
        assert!(point(Llsd::Integer(300)).is_err());
    }

    #[test]
    fn outfits_items_and_one_thing_to_give() {
        let id = Uuid::from_u128(7);
        // one id or a list, as the stock listener takes them
        for ids in [Llsd::Uuid(id), Llsd::Array(vec![Llsd::Uuid(id)])] {
            assert_eq!(
                get("LLAppearance", "detachItems", llsd_map! { "items_id" => ids }),
                Ok(ItemOp::TakeOff(vec![id]))
            );
        }
        assert!(get("LLAppearance", "wearOutfit", llsd_map! {}).is_err());
        assert!(get("IbashoAgent", "give", llsd_map! { "to" => id }).is_err());
        assert!(get("IbashoAgent", "give", llsd_map! { "to" => id, "item_id" => id, "folder_id" => id }).is_err());
    }

    #[test]
    fn wearables_by_type_and_slot() {
        assert!(get("IbashoAgent", "createWearable", llsd_map! { "type" => "hat" }).is_err());
        let id = Uuid::from_u128(7);
        let e = get(
            "IbashoAgent",
            "editWearable",
            llsd_map! { "item_id" => id, "slot" => 9, "texture_id" => id, "color" => vec![Llsd::Real(2.0), Llsd::Integer(0), Llsd::Integer(1)] },
        );
        let Ok(ItemOp::EditWearable(e)) = e else {
            panic!("{e:?}");
        };
        assert_eq!(e.textures, vec![("9".to_owned(), id)]);
        assert_eq!(e.color, Some([1.0, 0.0, 1.0]));
        assert!(get("IbashoAgent", "editWearable", llsd_map! { "item_id" => id }).is_err());
    }

    #[test]
    fn a_listing_knows_its_types_and_link_filters() {
        let id = Uuid::from_u128(7);
        let ok = |t: &str, l: &str| {
            get(
                "LLInventory",
                "collectDescendantsIf",
                llsd_map! { "folder_id" => id, "type" => t, "filter_links" => l },
            )
        };
        assert!(ok("animatn", "ONLY_LINKS").is_ok());
        assert!(ok("animation", "ONLY_LINKS").is_err());
        assert!(ok("animatn", "NO_LINKS").is_err());
    }
}
