//! A LEAP child for checking the agent bridge end to end: start the viewer
//! with `--leap <path of this program>` and it walks through the MVP ops the
//! way Ibasho's daemon would, then quits the viewer. Every request, answer
//! and event goes to the file in `BORAILIS_PROBE_OUT` (one notation line
//! each), and a summary to stderr (the viewer's log).
//!
//! Steps: listen to the event pumps, wait for STATE_STARTED, getID,
//! getPosition, people, objects nearby, sendChat, a 2 s move with `wait`,
//! sit on and touch the nearest object, stand, an IM to the nearest person,
//! a refused op, then forceQuit. With `BORAILIS_PROBE_OPS=1`, also the later
//! ops (`later_ops`), none of which spends anything.

use aurora_llsd::{Llsd, llsd_map};
use borailis_bridge::leap::{self, FrameReader, Message};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

struct Probe {
    stdin: std::io::Stdin,
    stdout: std::io::Stdout,
    frames: FrameReader,
    reply: String,
    command: String,
    next: i32,
    log: Option<std::fs::File>,
    pending: Vec<Message>,
    failures: u32,
}

impl Probe {
    fn note(&mut self, dir: &str, pump: &str, data: &Llsd) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{dir} {pump} {}", aurora_llsd::to_notation(data));
        }
    }

    fn read(&mut self) -> Option<Message> {
        let mut buf = [0u8; 65536];
        loop {
            match self.frames.next_frame() {
                Ok(Some(p)) => {
                    let m = leap::decode(&p).ok()?;
                    let (pump, data) = (m.pump.clone(), m.data.clone());
                    self.note("<", &pump, &data);
                    return Some(m);
                }
                Ok(None) => {}
                Err(_) => return None,
            }
            let n = self.stdin.read(&mut buf).ok()?;
            if n == 0 {
                return None;
            }
            self.frames.push(&buf[..n]);
        }
    }

    fn post(&mut self, pump: &str, mut data: Llsd) -> i32 {
        let id = self.next;
        self.next += 1;
        data.insert("reply", self.reply.clone());
        data.insert("reqid", id);
        self.note(">", pump, &data);
        let mut packet = Llsd::new_map();
        packet.insert("pump", pump);
        packet.insert("data", data);
        let text = aurora_llsd::to_notation(&packet);
        let _ = write!(self.stdout, "{}:{text}", text.len());
        let _ = self.stdout.flush();
        id
    }

    /// The answer to `id`; events read meanwhile are kept.
    fn answer(&mut self, id: i32, within: Duration) -> Option<Llsd> {
        if let Some(i) = self.pending.iter().position(|m| m.data.get("reqid") == &Llsd::Integer(id)) {
            return Some(self.pending.remove(i).data);
        }
        let end = Instant::now() + within;
        while Instant::now() < end {
            let m = self.read()?;
            if m.pump == self.reply && m.data.get("reqid") == &Llsd::Integer(id) {
                return Some(m.data);
            }
            self.pending.push(m);
        }
        None
    }

    fn ask(&mut self, pump: &str, op: &str, mut args: Llsd, within: Duration) -> Llsd {
        args.insert("op", op);
        let id = self.post(pump, args);
        let a = self.answer(id, within).unwrap_or_else(|| llsd_map! { "error" => "no answer" });
        let ok = !a.has("error");
        if !ok {
            self.failures += 1;
        }
        eprintln!(
            "probe: {pump} {op}: {}",
            if ok { "ok".to_owned() } else { format!("{:?}", a.get("error")) }
        );
        a
    }

    fn event(&mut self, pump: &str, within: Duration, want: impl Fn(&Llsd) -> bool) -> Option<Llsd> {
        if let Some(i) = self.pending.iter().position(|m| m.pump == pump && want(&m.data)) {
            return Some(self.pending.remove(i).data);
        }
        let end = Instant::now() + within;
        while Instant::now() < end {
            let m = self.read()?;
            if m.pump == pump && want(&m.data) {
                return Some(m.data);
            }
            self.pending.push(m);
        }
        None
    }
}

/// The ops after the MVP, those a demo can answer; an upload is only quoted.
fn later_ops(p: &mut Probe) {
    let s = Duration::from_secs;
    let at = p.ask("LLAgent", "getPosition", Llsd::new_map(), s(10));
    eprintln!("probe: position {at:?}");
    for (pump, op, args) in [
        ("IbashoAgent", "balance", Llsd::new_map()),
        ("IbashoAgent", "parcel", Llsd::new_map()),
        ("IbashoAgent", "attachPoints", Llsd::new_map()),
        ("IbashoAgent", "wearables", Llsd::new_map()),
        ("IbashoObjects", "selection", Llsd::new_map()),
        ("IbashoAgent", "spectator", llsd_map! { "on" => true }),
        ("IbashoAgent", "spectator", llsd_map! { "on" => false }),
        ("IbashoAgent", "renderUI", llsd_map! { "visible" => false }),
        ("IbashoAgent", "renderUI", llsd_map! { "visible" => true }),
    ] {
        p.ask(pump, op, args, s(15));
    }
    let made = p.ask(
        "IbashoBuild",
        "create",
        llsd_map! { "shape" => "box", "name" => "Probe box", "hollow" => 0.3 },
        s(25),
    );
    eprintln!("probe: made {made:?}");
    let id = made.get("id").clone();
    if !id.is_undef() {
        p.ask(
            "IbashoBuild",
            "modify",
            llsd_map! { "id" => id.clone(), "shape" => "torus", "fullbright" => true },
            s(10),
        );
        p.ask("IbashoBuild", "take", llsd_map! { "ids" => Llsd::Array(vec![id]) }, s(10));
    }
    if let Some(path) = std::env::var_os("BORAILIS_PROBE_UPLOAD") {
        let path = path.to_string_lossy().into_owned();
        let quote = p.ask("IbashoAgent", "upload", llsd_map! { "path" => path, "quote" => true }, s(60));
        eprintln!("probe: quote {quote:?}");
    }
    let outside = p.ask(
        "IbashoAgent",
        "upload",
        llsd_map! { "path" => "/etc/hostname", "quote" => true },
        s(10),
    );
    // that one is meant to fail
    p.failures = p.failures.saturating_sub(u32::from(outside.has("error")));
    eprintln!("probe: a file outside refused: {}", outside.has("error"));
}

/// The position answer's region coordinates.
fn position(p: &mut Probe) -> [f64; 3] {
    let at = p.ask("LLAgent", "getPosition", Llsd::new_map(), Duration::from_secs(10));
    std::array::from_fn(|i| at.get("region").at(i).as_f64())
}

fn point(v: [f64; 3]) -> Llsd {
    Llsd::Array(v.into_iter().map(Llsd::Real).collect())
}

/// A wall built across the way, a walk to the other side of it, two boxes
/// linked and unlinked, then a picture and a click on its middle.
fn walk_and_click(p: &mut Probe) {
    let s = Duration::from_secs;
    let from = position(p);
    let wall = p.ask(
        "IbashoBuild",
        "create",
        llsd_map! {
            "shape" => "box",
            "pos" => point([from[0] + 4.0, from[1], from[2]]),
            "scale" => point([0.5, 8.0, 5.0]),
        },
        s(25),
    );
    std::thread::sleep(s(2));
    let to = [from[0] + 8.0, from[1], from[2]];
    p.ask(
        "LLAgent",
        "startAutoPilot",
        llsd_map! { "position" => point(to), "stop_distance" => 1.0 },
        s(10),
    );
    let (mut aside, mut at) = (0.0f64, from);
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(250));
        at = position(p);
        aside = aside.max((at[1] - from[1]).abs());
        let state = p.ask("LLAgent", "getAutoPilot", Llsd::new_map(), s(10));
        if !state.get("enabled").as_bool() {
            break;
        }
    }
    let left = (at[0] - to[0]).hypot(at[1] - to[1]);
    eprintln!("probe: walked from {from:?} to {at:?}: {left:.2} m left, {aside:.2} m aside of the straight line");

    let mut ids = vec![wall.get("id").clone()];
    let copy = p.ask(
        "IbashoBuild",
        "duplicate",
        llsd_map! { "id" => ids[0].clone(), "offset" => point([0.0, 0.0, 5.0]) },
        s(25),
    );
    ids.push(copy.get("id").clone());
    let linked = p.ask("IbashoBuild", "link", llsd_map! { "ids" => Llsd::Array(ids.clone()) }, s(30));
    eprintln!("probe: linked {linked:?}");
    let got = p.ask(
        "IbashoObjects",
        "get",
        llsd_map! { "ids" => Llsd::Array(vec![ids[0].clone()]), "children" => true, "timeout" => 3 },
        s(10),
    );
    eprintln!("probe: with its children {got:?}");

    let menu = p.ask("IbashoAgent", "menu", Llsd::new_map(), s(15));
    eprintln!("probe: {} menu entries", menu.get("items").as_array().len());
    let found = p.ask("IbashoAgent", "menu", llsd_map! { "find" => "mini-map" }, s(15));
    eprintln!("probe: found {found:?}");
    for _ in 0..2 {
        let ran = p.ask(
            "IbashoAgent",
            "menuRun",
            llsd_map! { "id" => "common-world/common-mini-map" },
            s(15),
        );
        eprintln!("probe: mini-map {ran:?}");
    }
    let weather = p.ask("IbashoAgent", "weather", llsd_map! { "fall" => "snow", "wind" => 0.3 }, s(10));
    eprintln!("probe: weather {weather:?}");
    std::thread::sleep(s(5));

    if let Some(file) = std::env::var_os("BORAILIS_PROBE_SHOT") {
        let file = file.to_string_lossy().into_owned();
        let shot = p.ask(
            "LLViewerWindow",
            "saveSnapshot",
            llsd_map! { "filename" => file, "showui" => false },
            s(40),
        );
        eprintln!("probe: picture {shot:?}");
        for action in ["inspect", "touch"] {
            let hit = p.ask(
                "IbashoAgent",
                "clickAt",
                llsd_map! { "x" => 500, "y" => 600, "width" => 1000, "height" => 1000, "action" => action },
                s(10),
            );
            eprintln!("probe: click {hit:?}");
        }
    }
}

fn main() {
    let mut p = Probe {
        stdin: std::io::stdin(),
        stdout: std::io::stdout(),
        frames: FrameReader::default(),
        reply: String::new(),
        command: String::new(),
        next: 1,
        log: std::env::var_os("BORAILIS_PROBE_OUT").and_then(|f| std::fs::File::create(f).ok()),
        pending: Vec::new(),
        failures: 0,
    };
    let Some(hello) = p.read() else {
        eprintln!("probe: no handshake");
        std::process::exit(2);
    };
    p.reply = hello.pump;
    p.command = match hello.data.get("command") {
        Llsd::String(s) => s.clone(),
        _ => String::new(),
    };
    let s = Duration::from_secs;
    let command = p.command.clone();
    for source in ["IbashoEvents", "LLChat", "StartupState", "LLTeleport"] {
        p.ask(
            &command,
            "listen",
            llsd_map! { "source" => source, "listener" => format!("probe_{source}") },
            s(10),
        );
    }
    let apis = p.ask(&command, "getAPIs", Llsd::new_map(), s(10));
    eprintln!("probe: IbashoAgent listed: {}", apis.has("IbashoAgent"));
    p.ask("LLStartUp", "postStartupState", Llsd::new_map(), s(10));
    let started = p.event("StartupState", s(300), |d| d.get("str") == &Llsd::from("STATE_STARTED"));
    eprintln!("probe: in world: {}", started.is_some());
    if started.is_none() {
        std::process::exit(1);
    }
    // the demo's world settles in a few seconds
    std::thread::sleep(s(8));
    p.ask("LLAgent", "getID", Llsd::new_map(), s(10));
    p.ask("LLAgent", "getPosition", Llsd::new_map(), s(10));
    let people = p.ask("IbashoAgent", "people", llsd_map! { "dist" => 64 }, s(10));
    let objects = p.ask(
        "IbashoObjects",
        "nearby",
        llsd_map! { "dist" => 30, "limit" => 10, "timeout" => 4 },
        s(15),
    );
    p.ask(
        "LLChatBar",
        "sendChat",
        llsd_map! { "message" => "hello from the agent bridge" },
        s(10),
    );
    p.ask(
        "IbashoAgent",
        "move",
        llsd_map! { "forward" => 1, "secs" => 2, "wait" => true },
        s(15),
    );
    let nearest = objects.get("objects").at(0).get("id").clone();
    if !nearest.is_undef() {
        p.ask("LLAgent", "requestTouch", llsd_map! { "obj_uuid" => nearest.clone() }, s(10));
        p.ask("LLAgent", "requestSit", llsd_map! { "obj_uuid" => nearest }, s(10));
        std::thread::sleep(s(3));
        p.ask("LLAgent", "requestStand", Llsd::new_map(), s(10));
    }
    let person = people.get("people").at(0).get("id").clone();
    if !person.is_undef() {
        p.ask(
            "IbashoIM",
            "send",
            llsd_map! { "to" => person, "message" => "hi from the agent bridge" },
            s(10),
        );
    }
    let refused = p.ask("LLWindow", "keyDown", llsd_map! { "keycode" => 65 }, s(10));
    let refused_ok = refused.get("refused").as_bool();
    // that one is meant to fail
    p.failures = p.failures.saturating_sub(u32::from(refused.has("error")));
    eprintln!("probe: LLWindow refused as it should: {refused_ok}");
    let chat_seen = p.event("LLChat", s(5), |d| d.get("message") == &Llsd::from("hello from the agent bridge"));
    eprintln!("probe: own chat line heard: {}", chat_seen.is_some());
    let done = p.event("IbashoEvents", s(1), |d| d.get("event") == &Llsd::from("move_done"));
    eprintln!("probe: move_done seen: {}", done.is_some());
    if std::env::var_os("BORAILIS_PROBE_OPS").is_some() {
        later_ops(&mut p);
        walk_and_click(&mut p);
    }
    eprintln!("probe: {} unexpected failures", p.failures);
    if std::env::var_os("BORAILIS_PROBE_STAY").is_none() {
        p.ask("LLAppViewer", "forceQuit", Llsd::new_map(), s(10));
    }
    // stay until the viewer closes our stdin
    while p.read().is_some() {}
}
