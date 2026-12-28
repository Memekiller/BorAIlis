//! The APIs (LEAP pumps) the agent bridge answers, with their ops, for
//! `getAPIs` and `getAPI`, and which ops BorAIlis serves today.
//!
//! The Ibasho pump and op names follow Ibasho's documented API
//! (github.com/studio-quire/ibasho, viewer/README.md), so Ibasho's daemon
//! recognises BorAIlis as an Ibasho viewer; the stock pump names are Linden
//! Lab's (LLAgentListener, LLFloaterIMNearbyChatListener,
//! LLViewerControlListener…). An op listed but not served answers
//! `{error: "not implemented in BorAIlis yet"}`, so the daemon still sees
//! the full API and a client gets a clear answer.

pub struct Api {
    pub name: &'static str,
    pub desc: &'static str,
    /// (op, help, served)
    pub ops: &'static [(&'static str, &'static str, bool)],
}

pub const NOT_IMPLEMENTED: &str = "not implemented in BorAIlis yet";

/// Event pumps a client can `listen` to. `IbashoEvents` exists from the
/// start, like Ibasho's; the stock ones are the pumps Ibasho's daemon
/// listens to before login (daemon.py `EARLY_PUMPS`).
pub const EVENT_PUMPS: &[&str] = &["IbashoEvents", "LLChat", "LLTeleport", "LLAutopilot", "StartupState"];

/// The pump `LLNotifications forward` sends visible notifications to is
/// the client's own choice: any name with this prefix is accepted.
pub const IBASHO_EVENTS: &str = "IbashoEvents";

pub const APIS: &[Api] = &[
    Api {
        name: "IbashoIM",
        desc: "Instant messages: person to person, group chat, conferences",
        ops: &[
            ("send", "send {message, to | group_id | session_id} -> {session_id}", true),
            ("sessions", "sessions -> {sessions}", true),
            ("history", "history {session_id, count=20} -> {session, messages}", true),
            ("markRead", "markRead {session_id}", true),
            ("leave", "leave {session_id}", true),
            ("conference", "conference {ids, message?} -> {session_id}", true),
        ],
    },
    Api {
        name: "IbashoObjects",
        desc: "Objects in view: positions, names, owners, permissions, sale info",
        ops: &[
            (
                "nearby",
                "nearby {dist=20, limit=40, fetch=true, timeout=4, attachments=false, query?} -> {objects, timed_out?}",
                true,
            ),
            (
                "get",
                "get {ids, fetch=true, children=false, full=false, timeout} -> {objects, missing?}",
                true,
            ),
            ("find", "find {prefix} -> {ids}", true),
            ("request", "request {ids}", true),
            ("select", "select {ids, add?}", true),
            ("deselect", "deselect {ids?}", true),
            ("selection", "selection -> {objects}", true),
            ("buy", "buy {id, price}", true),
        ],
    },
    Api {
        name: "IbashoBuild",
        desc: "Create and change objects",
        ops: &[
            ("create", "create {shape, pos?, scale?, rot?, ...} -> {id, local_id}", true),
            ("modify", "modify {id | ids, ...}", true),
            ("duplicate", "duplicate {id, offset?, ...} -> {id}", true),
            ("rez", "rez {item_id, pos?, ...} -> {id}", true),
            ("link", "link {ids}", true),
            ("unlink", "unlink {ids}", true),
            ("take", "take {ids, copy?, folder_id?}", true),
            ("delete", "delete {ids}", true),
            ("returnObjects", "returnObjects {ids}", true),
        ],
    },
    Api {
        name: "IbashoAgent",
        desc: "The avatar: people, places, money, movement, the window",
        ops: &[
            ("balance", "balance -> {balance, known}", true),
            ("pay", "pay {to, amount, desc?}", true),
            ("give", "give {to, item_id | folder_id}", true),
            ("attach", "attach {item_id, point?, replace?}", true),
            ("detach", "detach {item_id | object_id}", true),
            ("attachPoints", "attachPoints -> {points}", true),
            ("offerFriendship", "offerFriendship {to, message?}", true),
            ("offerTeleport", "offerTeleport {to | ids, message?}", true),
            ("requestTeleport", "requestTeleport {to, message?}", true),
            ("joinGroup", "joinGroup {group_id}", true),
            ("leaveGroup", "leaveGroup {group_id}", true),
            ("activateGroup", "activateGroup {group_id}", true),
            ("setHome", "setHome", true),
            ("parcel", "parcel -> {region, parcel, my_voice}", true),
            ("people", "people {dist=64} -> {people}", true),
            ("friends", "friends -> {friends}", true),
            ("names", "names {ids, timeout=5} -> {names}", true),
            ("findAvatars", "findAvatars {name, limit=20, timeout=10} -> {avatars}", true),
            ("profile", "profile {id, timeout=10}", true),
            ("setProfile", "setProfile {about?, image_id?, timeout=20}", true),
            ("setDisplayName", "setDisplayName {name, timeout=30}", true),
            ("readNotecard", "readNotecard {item_id, timeout=20}", true),
            ("findRegion", "findRegion {name, timeout=10}", true),
            ("findPlaces", "findPlaces {query, ...}", true),
            ("textureStats", "textureStats {top=15}", false),
            ("upload", "upload {path, ...}: path inside the agent's upload folder", true),
            ("uploadMesh", "uploadMesh {path, ...}: path inside the agent's upload folder", true),
            ("wearables", "wearables", true),
            ("createWearable", "createWearable {type, ...}", true),
            ("editWearable", "editWearable {item_id, ...}", true),
            ("rebake", "rebake", true),
            (
                "move",
                "move {forward?, strafe?, up?, turn?, secs=1, run?, fly?, face?, wait?}",
                true,
            ),
            ("stop", "stop -> {was_moving, ...}", true),
            ("probeGround", "probeGround {points, top?, depth=40} -> {feet, points}", true),
            ("messages", "messages -> {date, count, max, left}", true),
            (
                "clickAt",
                "clickAt {x, y, width, height, action=touch|sit|walk|inspect, shot?} -> {hit, pos, id?, ...}: \
                 what a saveSnapshot picture shows at that pixel (BorAIlis's own)",
                true,
            ),
            (
                "menu",
                "menu {find?} -> {items: [{id, label, menu, enabled, on?}]}: the menu entries an agent may use \
                 (BorAIlis's own)",
                true,
            ),
            ("menuRun", "menuRun {id} -> {id, label, menu, enabled, on?}: use one of them", true),
            (
                "weather",
                "weather {on?, fall=none|rain|snow?, amount?, wind?, fog?, thunder?, northern_lights?} -> the same: \
                 the weather this viewer draws, seen here only; amounts 0..1",
                true,
            ),
            ("spectator", "spectator {on?} -> {on}", true),
            ("renderUI", "renderUI {visible?} -> {visible}", true),
            ("streamUI", "streamUI {on?, ...}", false),
            ("hideAvatars", "hideAvatars {mode?, ids?, except?, in_snapshots?}", false),
            ("getHidden", "getHidden", false),
        ],
    },
    Api {
        name: "LLAgent",
        desc: "The agent: position, sitting, standing, touching, teleports",
        ops: &[
            ("getID", "getID -> {id}", true),
            ("getPosition", "getPosition -> {region, global}", true),
            ("requestTeleport", "requestTeleport {regionname, x, y, z, skip_confirmation?}", true),
            ("requestSit", "requestSit {obj_uuid | position}", true),
            ("requestStand", "requestStand", true),
            ("requestTouch", "requestTouch {obj_uuid, face?}", true),
            (
                "startAutoPilot",
                "startAutoPilot {target_global | position | object, stop_distance?, allow_flying?}: walks round what is in the \
                 way. object (BorAIlis's own): an id, its first 8 characters, or part of a name or hover text, the \
                 nearest within dist=64; goes to a clear spot beside it -> {id, name?, pos, spot, dist, others?}, and \
                 with wait=SECONDS (any of the three) answers on arrival -> {arrived, at, left, ...}. position [x, y] is on \
                 our own level",
                true,
            ),
            ("setAutoPilotTarget", "setAutoPilotTarget {target_global | position}", true),
            ("stopAutoPilot", "stopAutoPilot", true),
            ("getAutoPilot", "getAutoPilot -> {enabled, target_global?, leader_id?}", true),
            (
                "startFollowPilot",
                "startFollowPilot {leader_id}: follow that avatar (Aurora's follow, with its distance and teleport recovery)",
                true,
            ),
            ("lookAt", "lookAt {obj_uuid | position}", true),
            (
                "getCamera",
                "getCamera -> {position, rotation, fov}: region metres, the view along local +x, vertical fov in radians",
                true,
            ),
            (
                "setCameraParams",
                "setCameraParams {camera_pos?, focus_pos?, camera_locked?, focus_locked?, distance?, ...}: as llSetCameraParams, then active",
                true,
            ),
            ("setFollowCamActive", "setFollowCamActive {active}", true),
            ("removeCameraParams", "removeCameraParams", true),
            ("resetAxes", "resetAxes {lookat?}: the body faces that direction", true),
            ("playAnimation", "playAnimation {item_id, inworld=false}", true),
            ("stopAnimation", "stopAnimation {item_id}", true),
            ("getAnimationInfo", "getAnimationInfo {item_id} -> {anim_info}", true),
            ("getNearbyObjectsList", "getNearbyObjectsList {dist} -> {result}", true),
            ("getAttachedObjectsList", "getAttachedObjectsList -> {attachments}", true),
            (
                "getAgentScreenPos",
                "getAgentScreenPos {avatar_id?} -> {x, y, onscreen}: from the window's bottom left",
                true,
            ),
            ("getGroups", "getGroups -> {groups}", true),
            (
                "getNearbyAvatarsList",
                "getNearbyAvatarsList {dist=64} -> {result: [{id, name, region_pos, global_pos}]}",
                true,
            ),
        ],
    },
    Api {
        name: "LLChatBar",
        desc: "Nearby chat",
        ops: &[("sendChat", "sendChat {message, channel=0, type=normal|whisper|shout}", true)],
    },
    Api {
        name: "LLAppearance",
        desc: "Outfits and worn items",
        ops: &[
            ("wearOutfit", "wearOutfit {folder_id | folder_name, append=false}", true),
            ("wearItems", "wearItems {items_id, replace=false}", true),
            ("detachItems", "detachItems {items_id}", true),
            ("getOutfitsList", "getOutfitsList -> {outfits: {id: name}}", true),
            ("getOutfitItems", "getOutfitItems {outfit_id} -> {items}", true),
        ],
    },
    Api {
        name: "LLInventory",
        desc: "The inventory",
        ops: &[
            ("getItemsInfo", "getItemsInfo {item_ids} -> {items, categories}", true),
            ("getFolderTypeNames", "getFolderTypeNames -> {names}", true),
            ("getAssetTypeNames", "getAssetTypeNames -> {names}", true),
            ("getBasicFolderID", "getBasicFolderID {ft_name} -> {id}", true),
            (
                "getDirectDescendants",
                "getDirectDescendants {folder_id} -> {items, categories}",
                true,
            ),
            (
                "collectDescendantsIf",
                "collectDescendantsIf {folder_id, name?, desc?, type?, filter_links?, limit?} -> {items, categories}",
                true,
            ),
        ],
    },
    Api {
        name: "LLGesture",
        desc: "Gestures",
        ops: &[
            ("getActiveGestures", "getActiveGestures -> {gestures}", true),
            ("isGesturePlaying", "isGesturePlaying {id} -> {playing}", true),
            ("startGesture", "startGesture {id}", true),
            ("stopGesture", "stopGesture {id}", true),
        ],
    },
    Api {
        name: "UI",
        desc: "The menu entries and values Ibasho reads",
        ops: &[
            (
                "call",
                "call {function: World.EnvSettings, parameter: sunrise|noon|sunset|midnight|region}",
                true,
            ),
            ("getValue", "getValue {path}: the balance shown in the status bar", true),
        ],
    },
    Api {
        name: "LLViewerControl",
        desc: "The settings the agent bridge exposes",
        ops: &[
            ("get", "get {group, key} -> {value}", true),
            ("set", "set {group, key, value}", true),
            ("toggle", "toggle {group, key}", true),
        ],
    },
    Api {
        name: "LLNotifications",
        desc: "Visible notifications",
        ops: &[
            ("forward", "forward {channel, pump, forward}", true),
            ("respond", "respond {uuid, response}", true),
            ("cancel", "cancel {uuid}", true),
        ],
    },
    Api {
        name: "LLStartUp",
        desc: "The viewer's startup state",
        ops: &[
            ("postStartupState", "postStartupState: post the current state on StartupState", true),
            ("getStateTable", "getStateTable -> the state names", true),
        ],
    },
    Api {
        name: "LLViewerWindow",
        desc: "Pictures of what the window shows, into the agent's sandbox",
        ops: &[(
            "saveSnapshot",
            "saveSnapshot {filename, showui?, type=COLOR}: filename directly in a folder of agent-bridge.json's shots_dirs",
            true,
        )],
    },
    Api {
        name: "LLAppViewer",
        desc: "Quitting the viewer",
        ops: &[("requestQuit", "requestQuit", true), ("forceQuit", "forceQuit", true)],
    },
];

pub fn api(name: &str) -> Option<&'static Api> {
    APIS.iter().find(|a| a.name == name)
}

/// Whether `pump` has `op` at all, and whether BorAIlis serves it.
pub fn lookup(pump: &str, op: &str) -> Option<bool> {
    api(pump)?.ops.iter().find(|(name, _, _)| *name == op).map(|(_, _, served)| *served)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_ibasho_apis_are_listed_with_their_documented_ops() {
        // daemon.py reads these four with getAPI to decide "Ibasho viewer"
        for name in ["IbashoAgent", "IbashoIM", "IbashoObjects", "IbashoBuild"] {
            assert!(api(name).is_some(), "{name}");
        }
        // policy.ALLOWED's names, a sample of each pump
        for (pump, op) in [
            ("IbashoIM", "conference"),
            ("IbashoObjects", "selection"),
            ("IbashoBuild", "returnObjects"),
            ("IbashoAgent", "findPlaces"),
            ("IbashoAgent", "probeGround"),
        ] {
            assert!(lookup(pump, op).is_some(), "{pump} {op}");
        }
    }

    #[test]
    fn op_names_are_unique_per_api() {
        for a in APIS {
            let mut names: Vec<_> = a.ops.iter().map(|o| o.0).collect();
            names.sort_unstable();
            let before = names.len();
            names.dedup();
            assert_eq!(before, names.len(), "{}", a.name);
        }
    }

    #[test]
    fn the_mvp_ops_are_served() {
        for (pump, op) in [
            ("IbashoIM", "send"),
            ("IbashoObjects", "nearby"),
            ("IbashoObjects", "get"),
            ("IbashoAgent", "people"),
            ("IbashoAgent", "move"),
            ("IbashoAgent", "stop"),
            ("LLAgent", "requestTeleport"),
            ("LLAgent", "requestSit"),
            ("LLAgent", "requestStand"),
            ("LLAgent", "requestTouch"),
            ("LLChatBar", "sendChat"),
        ] {
            assert_eq!(lookup(pump, op), Some(true), "{pump} {op}");
        }
        assert_eq!(lookup("IbashoAgent", "pay"), Some(true));
        assert_eq!(lookup("IbashoAgent", "streamUI"), Some(false));
        assert_eq!(lookup("LLWindow", "keyDown"), None);
    }
}
