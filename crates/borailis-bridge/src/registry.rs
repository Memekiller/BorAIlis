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
            ("history", "history {session_id, count=20} -> {session, messages}", false),
            ("markRead", "markRead {session_id}", false),
            ("leave", "leave {session_id}", false),
            ("conference", "conference {ids, message?} -> {session_id}", false),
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
            ("request", "request {ids}", false),
            ("select", "select {ids, add?}", false),
            ("deselect", "deselect {ids?}", false),
            ("selection", "selection -> {objects}", false),
            ("buy", "buy {id, price}", false),
        ],
    },
    Api {
        name: "IbashoBuild",
        desc: "Create and change objects",
        ops: &[
            ("create", "create {shape, pos?, scale?, rot?, ...} -> {id, local_id}", false),
            ("modify", "modify {id | ids, ...}", false),
            ("duplicate", "duplicate {id, offset?, ...} -> {id}", false),
            ("rez", "rez {item_id, pos?, ...} -> {id}", false),
            ("link", "link {ids}", false),
            ("unlink", "unlink {ids}", false),
            ("take", "take {ids, copy?, folder_id?}", false),
            ("delete", "delete {ids}", false),
            ("returnObjects", "returnObjects {ids}", false),
        ],
    },
    Api {
        name: "IbashoAgent",
        desc: "The avatar: people, places, money, movement, the window",
        ops: &[
            ("balance", "balance -> {balance, known}", false),
            ("pay", "pay {to, amount, desc?}", false),
            ("give", "give {to, item_id | folder_id}", false),
            ("attach", "attach {item_id, point?, replace?}", false),
            ("detach", "detach {item_id | object_id}", false),
            ("attachPoints", "attachPoints -> {points}", false),
            ("offerFriendship", "offerFriendship {to, message?}", false),
            ("offerTeleport", "offerTeleport {to | ids, message?}", false),
            ("requestTeleport", "requestTeleport {to, message?}", false),
            ("joinGroup", "joinGroup {group_id}", false),
            ("leaveGroup", "leaveGroup {group_id}", false),
            ("activateGroup", "activateGroup {group_id}", false),
            ("setHome", "setHome", false),
            ("parcel", "parcel -> {region, parcel, my_voice}", false),
            ("people", "people {dist=64} -> {people}", true),
            ("friends", "friends -> {friends}", true),
            ("names", "names {ids, timeout=5} -> {names}", true),
            ("findAvatars", "findAvatars {name, limit=20, timeout=10} -> {avatars}", false),
            ("profile", "profile {id, timeout=10}", false),
            ("setProfile", "setProfile {about?, image_id?, timeout=20}", false),
            ("setDisplayName", "setDisplayName {name, timeout=30}", false),
            ("readNotecard", "readNotecard {item_id, timeout=20}", false),
            ("findRegion", "findRegion {name, timeout=10}", false),
            ("findPlaces", "findPlaces {query, ...}", false),
            ("textureStats", "textureStats {top=15}", false),
            ("upload", "upload {path, ...}: path inside the agent's upload folder", false),
            ("uploadMesh", "uploadMesh {path, ...}: path inside the agent's upload folder", false),
            ("wearables", "wearables", false),
            ("createWearable", "createWearable {type, ...}", false),
            ("editWearable", "editWearable {item_id, ...}", false),
            ("rebake", "rebake", false),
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
            ("spectator", "spectator {on?} -> {on}", false),
            ("renderUI", "renderUI {visible?} -> {visible}", false),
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
                "startAutoPilot {target_global | position, stop_distance?, allow_flying?}: walks round what is in the way",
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
            ("lookAt", "lookAt {obj_uuid | position}", false),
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
        name: "LLViewerControl",
        desc: "The settings the agent bridge exposes",
        ops: &[
            ("get", "get {group, key} -> {value}", true),
            ("set", "set {group, key, value}", true),
            ("toggle", "toggle {group, key}", false),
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
        assert_eq!(lookup("IbashoAgent", "pay"), Some(false));
        assert_eq!(lookup("LLWindow", "keyDown"), None);
    }
}
