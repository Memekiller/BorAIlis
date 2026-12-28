// Original copyright notices of the code this file ports or follows, from
// Firestorm's sources (indra/):
//   [Firestorm] newview/llagentlistener.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The served ops' arguments, parsed and bounded before anything reaches
//! the viewer. Argument names and defaults follow Ibasho's API
//! (viewer/README.md) and Linden Lab's listeners (LLAgentListener,
//! LLFloaterIMNearbyChatListener, LLViewerControlListener); the bounds are
//! BorAIlis's own: a request outside them is refused with `{error}`, never
//! clamped silently into something else, except where a documented maximum
//! exists (Ibasho's `move` stops at 600 s).

use aurora_llsd::Llsd;
use uuid::Uuid;

pub mod items;
pub mod make;
pub mod menu;
pub mod world;

#[derive(Debug, Clone, PartialEq)]
pub enum ImTarget {
    Agent(Uuid),
    Group(Uuid),
    Session(Uuid),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Whisper,
    Normal,
    Shout,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SitTarget {
    Object(Uuid),
    /// Sit on the nearest object at this region position.
    Position([f32; 3]),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MoveArgs {
    pub forward: f32,
    pub strafe: f32,
    pub up: f32,
    /// Degrees a second, + clockwise.
    pub turn: f32,
    pub secs: f32,
    pub run: bool,
    pub fly: bool,
    /// Compass bearing to face first: 0 north, 90 east.
    pub face: Option<f32>,
    pub wait: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NearbyArgs {
    pub dist: f32,
    pub limit: usize,
    pub fetch: bool,
    pub timeout: f32,
    pub attachments: bool,
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GetArgs {
    pub ids: Vec<Uuid>,
    pub fetch: bool,
    pub children: bool,
    pub full: bool,
    pub timeout: f32,
}

/// Where a walk goes: global metres (LLAgent's own), or BorAIlis's
/// `position`, in the agent's region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Global([f64; 3]),
    Region([f32; 3]),
    /// `position` without a height: from our own, the floor is looked for.
    Level([f32; 2]),
}

/// A walk to an object rather than to a coordinate (BorAIlis's own).
#[derive(Debug, Clone, PartialEq)]
pub struct WalkToArgs {
    /// Its id, the first characters of it, or part of its name or hover text.
    pub object: String,
    /// How far around to look for a name, in metres.
    pub dist: f32,
    /// Seconds to wait for the names around.
    pub timeout: f32,
    pub stop_distance: f32,
    pub allow_flying: bool,
    /// Answer once arrived, or after this many seconds; 0: once under way.
    pub wait: f32,
}

/// What `clickAt` does with what the picture shows at that spot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    Touch,
    Sit,
    Walk,
    /// Nothing: only say what is there.
    Inspect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClickArgs {
    /// The spot, 0..1 across and down the picture.
    pub at: [f32; 2],
    pub action: ClickAction,
    /// The picture's file name (its folder and extension left out); none:
    /// the last one taken.
    pub shot: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    ImSend {
        message: String,
        to: ImTarget,
    },
    People {
        dist: f32,
    },
    Move(MoveArgs),
    Stop,
    Messages,
    ObjectsNearby(NearbyArgs),
    ObjectsGet(GetArgs),
    GetId,
    GetPosition,
    Teleport {
        region: String,
        pos: [f32; 3],
    },
    Sit(SitTarget),
    Stand,
    Touch {
        id: Uuid,
        face: i32,
    },
    SendChat {
        message: String,
        channel: i32,
        kind: ChatKind,
    },
    SettingGet {
        key: String,
    },
    SettingSet {
        key: String,
        value: Llsd,
    },
    /// LLNotifications forward: visible notifications go to `pump` (none:
    /// forwarding stops).
    NotificationsForward {
        pump: Option<String>,
    },
    /// LLNotifications respond: `response` maps button names to true, or
    /// `!!llTextBox!!` to the text typed.
    NotificationRespond {
        id: Uuid,
        response: Llsd,
    },
    /// LLNotifications cancel: dismissed without an answer.
    NotificationCancel {
        id: Uuid,
    },
    PostStartupState,
    GetStateTable,
    Quit {
        force: bool,
    },
    Names {
        ids: Vec<Uuid>,
        timeout: f32,
    },
    Friends,
    Sessions,
    GetGroups,
    /// Stop this far short; may fly there.
    AutoPilot {
        target: Place,
        stop_distance: f32,
        allow_flying: bool,
        /// Answer once arrived, or after this many seconds; 0: at once.
        wait: f32,
    },
    /// The same, to beside an object.
    WalkTo(WalkToArgs),
    /// LLAgent setAutoPilotTarget: the walk under way goes there instead.
    AutoPilotTarget(Place),
    /// IbashoAgent probeGround: what is underfoot at each point.
    ProbeGround {
        points: Vec<[f32; 2]>,
        top: Option<f32>,
        depth: f32,
    },
    World(world::WorldOp),
    Item(items::ItemOp),
    Make(make::MakeOp),
    /// The menus and the weather (BorAIlis's own).
    Menu(menu::MenuOp),
    /// IbashoAgent clickAt (BorAIlis's own).
    ClickAt(ClickArgs),
    StopAutoPilot,
    /// LLViewerWindow saveSnapshot: the window (`ui`) or the world alone,
    /// written at `path` (checked against the sandbox before it is carried out).
    Snapshot {
        path: std::path::PathBuf,
        ui: bool,
    },
    /// LLAgent getCamera: where the camera is and where it looks.
    GetCamera,
    /// LLAgent setCameraParams: follow-camera properties by their wire ids
    /// (llfollowcamparams.h), activation included, positions in region
    /// coordinates.
    SetCameraParams(Vec<(i32, f32)>),
    /// LLAgent setFollowCamActive.
    FollowCamActive(bool),
    /// LLAgent removeCameraParams.
    RemoveCameraParams,
    /// IbashoObjects find: objects in view whose id starts with `prefix`.
    FindObjects {
        prefix: String,
    },
    /// LLAgent startFollowPilot: follow `leader`.
    FollowPilot {
        leader: Uuid,
    },
    /// LLAgent getAutoPilot.
    GetAutoPilot,
    /// LLAgent getNearbyAvatarsList.
    NearbyAvatars {
        dist: f32,
    },
}

/// Longest text an op takes: an IM or chat line is split by the viewer at
/// 1023 bytes (aurora-net message_split.rs); past a few parts it is a flood.
pub const MAX_TEXT: usize = 4096;
pub const MAX_IDS: usize = 500;
/// The most objects `nearby` lists.
pub const MAX_NEARBY: usize = 5000;

pub type ArgResult<T> = Result<T, String>;

/// The typed op for a served `(pump, op)`. `None` for a pair this module
/// does not know (the caller checked the registry first).
pub fn parse(pump: &str, op: &str, a: &Llsd) -> Option<ArgResult<Op>> {
    Some(match (pump, op) {
        ("IbashoIM", "send") => im_send(a),
        ("IbashoAgent", "people") => num_or(a, "dist", 64.0, 0.0, 4096.0).map(|dist| Op::People { dist }),
        ("IbashoAgent", "move") => move_args(a).map(Op::Move),
        ("IbashoAgent", "stop") => Ok(Op::Stop),
        ("IbashoAgent", "messages") => Ok(Op::Messages),
        ("IbashoObjects", "nearby") => nearby(a).map(Op::ObjectsNearby),
        ("IbashoObjects", "get") => get(a).map(Op::ObjectsGet),
        ("LLAgent", "getID") => Ok(Op::GetId),
        ("LLAgent", "getPosition") => Ok(Op::GetPosition),
        ("LLAgent", "requestTeleport") => teleport(a),
        ("LLAgent", "requestSit") => sit(a),
        ("LLAgent", "requestStand") => Ok(Op::Stand),
        ("LLAgent", "requestTouch") => touch(a),
        ("LLChatBar", "sendChat") => send_chat(a),
        ("LLViewerControl", "get") => setting_key(a).map(|key| Op::SettingGet { key }),
        ("LLViewerControl", "set") => setting_key(a).map(|key| Op::SettingSet {
            key,
            value: a.get("value").clone(),
        }),
        ("LLNotifications", "forward") => forward(a),
        ("LLNotifications", "respond") => respond(a),
        ("LLNotifications", "cancel") => uuid(a, "uuid").map(|id| Op::NotificationCancel { id }),
        ("LLStartUp", "postStartupState") => Ok(Op::PostStartupState),
        ("LLStartUp", "getStateTable") => Ok(Op::GetStateTable),
        ("LLAppViewer", "requestQuit") => Ok(Op::Quit { force: false }),
        ("LLAppViewer", "forceQuit") => Ok(Op::Quit { force: true }),
        ("IbashoAgent", "names") => uuids(a, "ids").and_then(|ids| {
            Ok(Op::Names {
                ids,
                timeout: timeout(a, 5.0)?,
            })
        }),
        ("IbashoAgent", "friends") => Ok(Op::Friends),
        ("IbashoIM", "sessions") => Ok(Op::Sessions),
        ("LLAgent", "getGroups") => Ok(Op::GetGroups),
        ("LLAgent", "startAutoPilot") => autopilot(a),
        ("LLAgent", "setAutoPilotTarget") => place(a).map(Op::AutoPilotTarget),
        ("IbashoAgent", "probeGround") => probe_ground(a),
        ("IbashoAgent", "clickAt") => click_at(a).map(Op::ClickAt),
        ("LLAgent", "stopAutoPilot") => Ok(Op::StopAutoPilot),
        ("LLViewerWindow", "saveSnapshot") => snapshot(a),
        ("LLAgent", "getCamera") => Ok(Op::GetCamera),
        ("LLAgent", "setCameraParams") => camera_params(a),
        ("LLAgent", "setFollowCamActive") => flag(a, "active", false).map(Op::FollowCamActive),
        ("LLAgent", "removeCameraParams") => Ok(Op::RemoveCameraParams),
        ("IbashoObjects", "find") => find(a),
        ("LLAgent", "startFollowPilot") => uuid(a, "leader_id").map(|leader| Op::FollowPilot { leader }),
        ("LLAgent", "getAutoPilot") => Ok(Op::GetAutoPilot),
        ("LLAgent", "getNearbyAvatarsList") => num_or(a, "dist", 64.0, 0.0, 4096.0).map(|dist| Op::NearbyAvatars { dist }),
        _ => {
            return world::parse(pump, op, a)
                .map(|r| r.map(Op::World))
                .or_else(|| items::parse(pump, op, a).map(|r| r.map(Op::Item)))
                .or_else(|| make::parse(pump, op, a).map(|r| r.map(Op::Make)))
                .or_else(|| menu::parse(pump, op, a).map(|r| r.map(Op::Menu)));
        }
    })
}

fn im_send(a: &Llsd) -> ArgResult<Op> {
    let message = text(a, "message", MAX_TEXT)?;
    let targets = [
        ("to", ImTarget::Agent as fn(Uuid) -> ImTarget),
        ("group_id", ImTarget::Group),
        ("session_id", ImTarget::Session),
    ];
    let mut found = None;
    for (key, make) in targets {
        if a.has(key) {
            if found.is_some() {
                return Err("give one of to, group_id or session_id".into());
            }
            found = Some(make(uuid(a, key)?));
        }
    }
    let to = found.ok_or("to, group_id or session_id is needed")?;
    Ok(Op::ImSend { message, to })
}

fn move_args(a: &Llsd) -> ArgResult<MoveArgs> {
    let face = match a.get("face") {
        Llsd::Undef => None,
        _ => Some(num(a, "face")?.rem_euclid(360.0)),
    };
    Ok(MoveArgs {
        forward: num_or(a, "forward", 0.0, -1.0, 1.0)?,
        strafe: num_or(a, "strafe", 0.0, -1.0, 1.0)?,
        up: num_or(a, "up", 0.0, -1.0, 1.0)?,
        turn: num_or(a, "turn", 0.0, -720.0, 720.0)?,
        // Ibasho: "up to 600"
        secs: num_or(a, "secs", 1.0, 0.0, f32::INFINITY)?.min(600.0),
        run: flag(a, "run", false)?,
        fly: flag(a, "fly", false)?,
        face,
        wait: flag(a, "wait", false)?,
    })
}

fn nearby(a: &Llsd) -> ArgResult<NearbyArgs> {
    let query = match a.get("query") {
        Llsd::Undef => None,
        _ => Some(text(a, "query", 100)?),
    };
    Ok(NearbyArgs {
        dist: num_or(a, "dist", 20.0, 0.0, 1024.0)?,
        // Ibasho asks for up to 2000 (without names) to resolve a short id
        limit: num_or(a, "limit", 40.0, 1.0, MAX_NEARBY as f32)? as usize,
        fetch: flag(a, "fetch", true)?,
        timeout: num_or(a, "timeout", 4.0, 0.0, 60.0)?,
        attachments: flag(a, "attachments", false)?,
        query,
    })
}

fn get(a: &Llsd) -> ArgResult<GetArgs> {
    let ids = uuids(a, "ids")?;
    Ok(GetArgs {
        ids,
        fetch: flag(a, "fetch", true)?,
        children: flag(a, "children", false)?,
        full: flag(a, "full", false)?,
        timeout: num_or(a, "timeout", 4.0, 0.0, 60.0)?,
    })
}

fn teleport(a: &Llsd) -> ArgResult<Op> {
    let region = text(a, "regionname", 64)?;
    // a region's name, never a path or a link (Ibasho policy REGION_NAME)
    if region.chars().any(|c| c.is_control() || "/\\:?#%&<>\"".contains(c)) {
        return Err("regionname must be a region's name".into());
    }
    let pos = [
        num_or(a, "x", 128.0, 0.0, 256.0)?,
        num_or(a, "y", 128.0, 0.0, 256.0)?,
        num_or(a, "z", 0.0, 0.0, 4096.0)?,
    ];
    Ok(Op::Teleport { region, pos })
}

/// `target_global`, or `position` in the agent's region.
fn place(a: &Llsd) -> ArgResult<Place> {
    let height = |z: f64| (-100.0..=10_000.0).contains(&z);
    if a.has("position") {
        if a.has("target_global") {
            return Err("give one of target_global or position".into());
        }
        let v = a.get("position").as_array();
        let level = v.len() == 2;
        let p = if level {
            let mut m = Llsd::new_map();
            m.insert("position", Llsd::Array(vec![v[0].clone(), v[1].clone(), Llsd::Integer(0)]));
            vec3(&m, "position")?
        } else {
            vec3(a, "position")?
        };
        // a neighbour's ground too: a region or two away
        if p[..2].iter().any(|c| c.abs() > 1024.0) || !height(p[2] as f64) {
            return Err("position is out of range".into());
        }
        return Ok(if level { Place::Level([p[0], p[1]]) } else { Place::Region(p) });
    }
    let bad = || "target_global must be [x, y, z] in global metres".to_owned();
    let v = a.get("target_global").as_array();
    if v.len() != 3 {
        return Err(bad());
    }
    let mut target = [0.0f64; 3];
    for (i, c) in v.iter().enumerate() {
        target[i] = match c {
            Llsd::Real(r) if r.is_finite() => *r,
            Llsd::Integer(n) => *n as f64,
            _ => return Err(bad()),
        };
    }
    if !height(target[2]) {
        return Err("target_global's height is out of range".into());
    }
    Ok(Place::Global(target))
}

fn autopilot(a: &Llsd) -> ArgResult<Op> {
    if a.has("object") {
        if a.has("position") || a.has("target_global") {
            return Err("give one of object, position or target_global".into());
        }
        return Ok(Op::WalkTo(WalkToArgs {
            object: text(a, "object", 100)?.trim().to_owned(),
            dist: num_or(a, "dist", 64.0, 1.0, 256.0)?,
            timeout: num_or(a, "timeout", 8.0, 0.0, 60.0)?,
            stop_distance: num_or(a, "stop_distance", 0.5, 0.0, 256.0)?,
            allow_flying: flag(a, "allow_flying", true)?,
            wait: num_or(a, "wait", 0.0, 0.0, 120.0)?,
        }));
    }
    let wait = num_or(a, "wait", 0.0, 0.0, 120.0)?;
    // an arrival waited for must be one the walk can make: at 0 it steps to
    // and fro over the spot
    let least = if wait > 0.0 { 0.5 } else { 0.0 };
    Ok(Op::AutoPilot {
        target: place(a)?,
        stop_distance: num_or(a, "stop_distance", 0.0, 0.0, 256.0)?.max(least),
        allow_flying: flag(a, "allow_flying", true)?,
        wait,
    })
}

/// Ibasho: "at up to 256 points".
pub const MAX_PROBES: usize = 256;

fn probe_ground(a: &Llsd) -> ArgResult<Op> {
    let bad = || format!("points must be 1 to {MAX_PROBES} pairs [x, y]");
    let list = a.get("points").as_array();
    if list.is_empty() || list.len() > MAX_PROBES {
        return Err(bad());
    }
    let mut points = Vec::with_capacity(list.len());
    for p in list {
        let c = p.as_array();
        if c.len() < 2 {
            return Err(bad());
        }
        let mut at = [0.0; 2];
        for (i, v) in c.iter().take(2).enumerate() {
            at[i] = plain_num(v).filter(|n| n.abs() <= 1024.0).ok_or_else(bad)?;
        }
        points.push(at);
    }
    let top = match a.get("top") {
        Llsd::Undef => None,
        _ => Some(num_or(a, "top", 0.0, -100.0, 10_000.0)?),
    };
    Ok(Op::ProbeGround {
        points,
        top,
        depth: num_or(a, "depth", 40.0, 0.1, 256.0)?,
    })
}

/// `clickAt {x, y, width, height, action?, shot?}`: a pixel of the picture
/// as the client saw it (it may have shrunk it: `width` and `height` are the
/// ones it counted in).
fn click_at(a: &Llsd) -> ArgResult<ClickArgs> {
    let (w, h) = (num(a, "width")?, num(a, "height")?);
    if !(1.0..=65_536.0).contains(&w) || !(1.0..=65_536.0).contains(&h) {
        return Err("width and height are the picture's size in pixels".into());
    }
    let (x, y) = (num(a, "x")?, num(a, "y")?);
    if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
        return Err("x and y must be inside the picture".into());
    }
    let action = match a.get("action") {
        Llsd::Undef => ClickAction::Touch,
        Llsd::String(s) => match s.as_str() {
            "touch" => ClickAction::Touch,
            "sit" => ClickAction::Sit,
            "walk" => ClickAction::Walk,
            "inspect" => ClickAction::Inspect,
            _ => return Err("action must be touch, sit, walk or inspect".into()),
        },
        _ => return Err("action must be touch, sit, walk or inspect".into()),
    };
    let shot = match a.get("shot") {
        Llsd::Undef => None,
        _ => Some(shot_name(std::path::Path::new(&text(a, "shot", 1024)?))),
    };
    Ok(ClickArgs {
        at: [x / w, y / h],
        action,
        shot,
    })
}

/// A picture's name whatever its folder and extension: Ibasho's daemon turns
/// the file the viewer wrote into a JPEG of the same name.
pub fn shot_name(path: &std::path::Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// LLAgentListener::setFollowCamParams's keys (llagentlistener.cpp), as
/// llSetCameraParams's (FOLLOWCAM_* of llfollowcamparams.h): (key, first
/// wire id, components).
const CAMERA_KEYS: &[(&str, i32, usize)] = &[
    ("camera_pitch", 0, 1),
    ("focus_offset", 2, 3),
    ("camera_lag", 5, 1),
    ("focus_lag", 6, 1),
    ("distance", 7, 1),
    ("behindness_angle", 8, 1),
    ("behindness_lag", 9, 1),
    ("camera_threshold", 10, 1),
    ("focus_threshold", 11, 1),
    ("camera_pos", 14, 3),
    ("focus_pos", 18, 3),
    ("camera_locked", 21, 1),
    ("focus_locked", 22, 1),
];
/// FOLLOWCAM_ACTIVE: setCameraParams sets, "and then activates it".
pub const CAMERA_ACTIVE: i32 = 12;

fn camera_params(a: &Llsd) -> ArgResult<Op> {
    let mut props = Vec::new();
    for (key, id, n) in CAMERA_KEYS {
        if a.get(key).is_undef() {
            continue;
        }
        if *n == 3 {
            let c = vec3(a, key)?;
            if c.iter().any(|x| x.abs() > 100_000.0) {
                return Err(format!("{key} is out of range"));
            }
            for (i, x) in c.iter().enumerate() {
                props.push((id + i as i32, *x));
            }
        } else if key.ends_with("_locked") {
            props.push((*id, if flag(a, key, false)? { 1.0 } else { 0.0 }));
        } else {
            props.push((*id, num(a, key)?));
        }
    }
    props.push((CAMERA_ACTIVE, 1.0));
    Ok(Op::SetCameraParams(props))
}

fn find(a: &Llsd) -> ArgResult<Op> {
    let prefix = text(a, "prefix", 36)?.trim().to_ascii_lowercase();
    if !prefix.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err("prefix must be the start of an id".into());
    }
    Ok(Op::FindObjects { prefix })
}

fn forward(a: &Llsd) -> ArgResult<Op> {
    if !flag(a, "forward", true)? {
        return Ok(Op::NotificationsForward { pump: None });
    }
    Ok(Op::NotificationsForward {
        pump: Some(text(a, "pump", 64)?),
    })
}

fn respond(a: &Llsd) -> ArgResult<Op> {
    let id = uuid(a, "uuid")?;
    let response = a.get("response").clone();
    let Llsd::Map(m) = &response else {
        return Err("response must be a map of button names".into());
    };
    if m.len() > 32
        || m.iter()
            .any(|(k, v)| k.len() > 128 || matches!(v, Llsd::String(s) if s.len() > 1024))
    {
        return Err("response is too large".into());
    }
    Ok(Op::NotificationRespond { id, response })
}

fn snapshot(a: &Llsd) -> ArgResult<Op> {
    let path = std::path::PathBuf::from(text(a, "filename", 1024)?);
    // DEPTH (and anything else) stops the Second Life viewer; only a picture here
    match a.get("type") {
        Llsd::Undef => {}
        Llsd::String(t) if t == "COLOR" => {}
        _ => return Err("type must be COLOR".into()),
    }
    Ok(Op::Snapshot {
        path,
        ui: flag(a, "showui", true)?,
    })
}

fn sit(a: &Llsd) -> ArgResult<Op> {
    if a.has("obj_uuid") {
        return Ok(Op::Sit(SitTarget::Object(uuid(a, "obj_uuid")?)));
    }
    if a.has("position") {
        return Ok(Op::Sit(SitTarget::Position(vec3(a, "position")?)));
    }
    Err("obj_uuid or position is needed".into())
}

fn touch(a: &Llsd) -> ArgResult<Op> {
    let id = uuid(a, "obj_uuid")?;
    let face = num_or(a, "face", 0.0, -1.0, 255.0)?;
    if face.fract() != 0.0 {
        return Err("face must be a whole number".into());
    }
    Ok(Op::Touch { id, face: face as i32 })
}

fn send_chat(a: &Llsd) -> ArgResult<Op> {
    let message = text(a, "message", MAX_TEXT)?;
    // a whole 32-bit number, never text or a fraction (Ibasho policy
    // chat_channel: the viewer would read those its own way)
    let channel = match a.get("channel") {
        Llsd::Undef => 0,
        Llsd::Integer(i) => *i,
        Llsd::Real(r) if r.fract() == 0.0 && *r >= i32::MIN as f64 && *r <= i32::MAX as f64 => *r as i32,
        _ => return Err("channel must be a whole number".into()),
    };
    let kind = match a.get("type") {
        Llsd::Undef => ChatKind::Normal,
        Llsd::String(s) => match s.as_str() {
            "normal" | "say" | "" => ChatKind::Normal,
            "whisper" => ChatKind::Whisper,
            "shout" => ChatKind::Shout,
            _ => return Err("type must be normal, whisper or shout".into()),
        },
        _ => return Err("type must be normal, whisper or shout".into()),
    };
    // a "/N text" or "/-N text" line on channel 0 goes to channel N, as the
    // chat bar sends it (FSNearbyChat::stripChannelNumber, which Aurora's
    // ui::chat::parse_channel ports): Ibasho's daemon sends a negative
    // channel that way. Only the channel prefix: nothing else of the chat
    // bar (its commands, gestures) applies to the agent's lines.
    let (channel, message) = if channel == 0 {
        channel_prefix(&message)
    } else {
        (channel, message)
    };
    if channel == 0 && message.trim().is_empty() {
        return Err("message is empty".into());
    }
    Ok(Op::SendChat { message, channel, kind })
}

/// "/5 text", "/5text", "/-4242 ping": (channel, text); anything else is
/// channel 0 as it is.
fn channel_prefix(text: &str) -> (i32, String) {
    if let Some(rest) = text.strip_prefix('/') {
        let sign = usize::from(rest.starts_with('-'));
        let digits = rest[sign..].chars().take_while(char::is_ascii_digit).count();
        if digits > 0
            && let Ok(ch) = rest[..sign + digits].parse::<i32>()
        {
            return (ch, rest[sign + digits..].trim_start().to_owned());
        }
    }
    (0, text.to_owned())
}

fn setting_key(a: &Llsd) -> ArgResult<String> {
    text(a, "key", 128)
}

// ---- argument readers ----

fn text(a: &Llsd, key: &str, max: usize) -> ArgResult<String> {
    match a.get(key) {
        Llsd::String(s) if s.trim().is_empty() => Err(format!("{key} is empty")),
        Llsd::String(s) if s.len() > max => Err(format!("{key} is over {max} bytes")),
        Llsd::String(s) => Ok(s.clone()),
        Llsd::Undef => Err(format!("{key} is needed")),
        _ => Err(format!("{key} must be text")),
    }
}

fn uuid(a: &Llsd, key: &str) -> ArgResult<Uuid> {
    match a.get(key) {
        Llsd::Uuid(u) if !u.is_nil() => Ok(*u),
        Llsd::String(s) => match Uuid::parse_str(s.trim()) {
            Ok(u) if !u.is_nil() => Ok(u),
            _ => Err(format!("{key} must be an id")),
        },
        Llsd::Undef => Err(format!("{key} is needed")),
        _ => Err(format!("{key} must be an id")),
    }
}

/// Text that may be empty; `None` when it isn't there.
fn optional(a: &Llsd, key: &str, max: usize) -> ArgResult<Option<String>> {
    match a.get(key) {
        Llsd::Undef => Ok(None),
        Llsd::String(s) if s.len() > max => Err(format!("{key} is over {max} bytes")),
        Llsd::String(s) => Ok(Some(s.clone())),
        _ => Err(format!("{key} must be text")),
    }
}

/// An id where nil (or "") means none.
fn uuid_or_nil(a: &Llsd, key: &str) -> ArgResult<Uuid> {
    match a.get(key) {
        Llsd::Uuid(u) => Ok(*u),
        Llsd::String(s) if s.is_empty() => Ok(Uuid::nil()),
        Llsd::String(s) => Uuid::parse_str(s.trim()).map_err(|_| format!("{key} must be an id")),
        Llsd::Undef => Err(format!("{key} is needed")),
        _ => Err(format!("{key} must be an id")),
    }
}

/// How long an answer from the grid is waited for, in seconds.
fn timeout(a: &Llsd, default: f32) -> ArgResult<f32> {
    num_or(a, "timeout", default, 0.1, 600.0)
}

fn uuids(a: &Llsd, key: &str) -> ArgResult<Vec<Uuid>> {
    let list = match a.get(key) {
        Llsd::Array(v) => v,
        Llsd::Undef => return Err(format!("{key} is needed")),
        _ => return Err(format!("{key} must be a list of ids")),
    };
    if list.is_empty() || list.len() > MAX_IDS {
        return Err(format!("{key} must hold 1 to {MAX_IDS} ids"));
    }
    list.iter()
        .map(|v| {
            let mut m = Llsd::new_map();
            m.insert("id", v.clone());
            uuid(&m, "id").map_err(|_| format!("{key} must be a list of ids"))
        })
        .collect()
}

/// A number of a list, if it is one.
fn plain_num(v: &Llsd) -> Option<f32> {
    match v {
        Llsd::Integer(i) => Some(*i as f32),
        Llsd::Real(r) if r.is_finite() => Some(*r as f32),
        _ => None,
    }
}

fn num(a: &Llsd, key: &str) -> ArgResult<f32> {
    let v = match a.get(key) {
        Llsd::Integer(i) => *i as f64,
        Llsd::Real(r) => *r,
        Llsd::Undef => return Err(format!("{key} is needed")),
        _ => return Err(format!("{key} must be a number")),
    };
    if !v.is_finite() {
        return Err(format!("{key} must be a number"));
    }
    Ok(v as f32)
}

fn num_or(a: &Llsd, key: &str, default: f32, min: f32, max: f32) -> ArgResult<f32> {
    if a.get(key).is_undef() {
        return Ok(default);
    }
    let v = num(a, key)?;
    if v < min || v > max {
        return Err(format!("{key} must be between {min} and {max}"));
    }
    Ok(v)
}

fn flag(a: &Llsd, key: &str, default: bool) -> ArgResult<bool> {
    match a.get(key) {
        Llsd::Undef => Ok(default),
        Llsd::Boolean(b) => Ok(*b),
        Llsd::Integer(0) => Ok(false),
        Llsd::Integer(1) => Ok(true),
        _ => Err(format!("{key} must be true or false")),
    }
}

fn vec3(a: &Llsd, key: &str) -> ArgResult<[f32; 3]> {
    let v = a.get(key).as_array();
    if v.len() != 3 {
        return Err(format!("{key} must be [x, y, z]"));
    }
    let mut out = [0.0; 3];
    for (i, c) in v.iter().enumerate() {
        let mut m = Llsd::new_map();
        m.insert("c", c.clone());
        out[i] = num(&m, "c").map_err(|_| format!("{key} must be [x, y, z]"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
