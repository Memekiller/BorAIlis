use super::*;
use aurora_llsd::llsd_map;

const A: &str = "11111111-2222-3333-4444-555555555555";

fn ok(pump: &str, op: &str, a: Llsd) -> Op {
    parse(pump, op, &a).expect("known").expect("valid")
}

fn err(pump: &str, op: &str, a: Llsd) -> String {
    parse(pump, op, &a).expect("known").expect_err("refused")
}

#[test]
fn unknown_pairs_are_not_parsed() {
    assert!(parse("LLWindow", "keyDown", &Llsd::new_map()).is_none());
    assert!(parse("IbashoAgent", "streamUI", &Llsd::new_map()).is_none());
}

#[test]
fn im_send_takes_exactly_one_target() {
    let id = Uuid::parse_str(A).expect("uuid");
    assert_eq!(
        ok("IbashoIM", "send", llsd_map! { "message" => "hi", "to" => A }),
        Op::ImSend {
            message: "hi".into(),
            to: ImTarget::Agent(id)
        }
    );
    assert_eq!(
        ok("IbashoIM", "send", llsd_map! { "message" => "hi", "group_id" => Llsd::Uuid(id) }),
        Op::ImSend {
            message: "hi".into(),
            to: ImTarget::Group(id)
        }
    );
    err("IbashoIM", "send", llsd_map! { "message" => "hi" });
    err("IbashoIM", "send", llsd_map! { "message" => "hi", "to" => A, "session_id" => A });
    err("IbashoIM", "send", llsd_map! { "message" => "  ", "to" => A });
    err("IbashoIM", "send", llsd_map! { "message" => "hi", "to" => "not-an-id" });
    err("IbashoIM", "send", llsd_map! { "message" => "hi", "to" => Uuid::nil().to_string() });
    err("IbashoIM", "send", llsd_map! { "message" => "x".repeat(MAX_TEXT + 1), "to" => A });
    err("IbashoIM", "send", llsd_map! { "message" => 5, "to" => A });
}

#[test]
fn send_chat_reads_channel_and_type_like_the_chat_bar() {
    assert_eq!(
        ok("LLChatBar", "sendChat", llsd_map! { "message" => "hello" }),
        Op::SendChat {
            message: "hello".into(),
            channel: 0,
            kind: ChatKind::Normal
        }
    );
    assert_eq!(
        ok(
            "LLChatBar",
            "sendChat",
            llsd_map! { "message" => "x", "channel" => -42, "type" => "shout" }
        ),
        Op::SendChat {
            message: "x".into(),
            channel: -42,
            kind: ChatKind::Shout
        }
    );
    assert!(matches!(
        ok("LLChatBar", "sendChat", llsd_map! { "message" => "x", "channel" => 7.0 }),
        Op::SendChat { channel: 7, .. }
    ));
    for bad in [Llsd::from("7"), Llsd::Real(7.5), Llsd::Real(1e12)] {
        err("LLChatBar", "sendChat", llsd_map! { "message" => "x", "channel" => bad });
    }
    err("LLChatBar", "sendChat", llsd_map! { "message" => "x", "type" => "sing" });
}

#[test]
fn move_bounds_and_defaults() {
    let Op::Move(m) = ok("IbashoAgent", "move", Llsd::new_map()) else {
        panic!("move")
    };
    assert_eq!((m.forward, m.secs, m.face, m.wait), (0.0, 1.0, None, false));
    let Op::Move(m) = ok(
        "IbashoAgent",
        "move",
        llsd_map! { "forward" => 1, "turn" => -90, "secs" => 9000, "face" => -90, "run" => true },
    ) else {
        panic!("move")
    };
    assert_eq!((m.forward, m.turn, m.secs, m.face, m.run), (1.0, -90.0, 600.0, Some(270.0), true));
    err("IbashoAgent", "move", llsd_map! { "forward" => 2 });
    err("IbashoAgent", "move", llsd_map! { "secs" => -1 });
    err("IbashoAgent", "move", llsd_map! { "strafe" => Llsd::Real(f64::NAN) });
    err("IbashoAgent", "move", llsd_map! { "fly" => "yes" });
}

#[test]
fn objects_nearby_and_get() {
    let Op::ObjectsNearby(n) = ok("IbashoObjects", "nearby", Llsd::new_map()) else {
        panic!("nearby")
    };
    assert_eq!((n.dist, n.limit, n.fetch, n.attachments, n.query), (20.0, 40, true, false, None));
    err("IbashoObjects", "nearby", llsd_map! { "limit" => 0 });
    assert!(matches!(
        ok("IbashoObjects", "nearby", llsd_map! { "limit" => 2000 }),
        Op::ObjectsNearby(_)
    ));
    err("IbashoObjects", "nearby", llsd_map! { "limit" => 6000 });
    err("IbashoObjects", "nearby", llsd_map! { "dist" => 5000 });
    let Op::ObjectsGet(g) = ok("IbashoObjects", "get", llsd_map! { "ids" => vec![Llsd::from(A)] }) else {
        panic!("get")
    };
    assert_eq!(g.ids.len(), 1);
    err("IbashoObjects", "get", llsd_map! { "ids" => Llsd::new_array() });
    err("IbashoObjects", "get", llsd_map! { "ids" => vec![Llsd::from("nope")] });
    let many: Vec<Llsd> = (0..=MAX_IDS).map(|_| Llsd::from(A)).collect();
    err("IbashoObjects", "get", llsd_map! { "ids" => many });
}

#[test]
fn teleport_takes_a_region_name_never_a_link() {
    assert_eq!(
        ok(
            "LLAgent",
            "requestTeleport",
            llsd_map! { "regionname" => "Sandbox Plaza", "x" => 10, "y" => 20.5, "z" => 30 }
        ),
        Op::Teleport {
            region: "Sandbox Plaza".into(),
            pos: [10.0, 20.5, 30.0]
        }
    );
    for bad in ["secondlife://Foo/1/2/3", "a/b", "a?b", "a\nb", "http:x"] {
        err("LLAgent", "requestTeleport", llsd_map! { "regionname" => bad });
    }
    err("LLAgent", "requestTeleport", llsd_map! { "regionname" => "R", "x" => 300 });
}

#[test]
fn sit_and_touch() {
    let id = Uuid::parse_str(A).expect("uuid");
    assert_eq!(
        ok("LLAgent", "requestSit", llsd_map! { "obj_uuid" => A }),
        Op::Sit(SitTarget::Object(id))
    );
    assert_eq!(
        ok(
            "LLAgent",
            "requestSit",
            llsd_map! { "position" => vec![Llsd::from(1), Llsd::Real(2.0), Llsd::from(3)] }
        ),
        Op::Sit(SitTarget::Position([1.0, 2.0, 3.0]))
    );
    err("LLAgent", "requestSit", Llsd::new_map());
    err("LLAgent", "requestSit", llsd_map! { "position" => vec![Llsd::from(1)] });
    assert_eq!(
        ok("LLAgent", "requestTouch", llsd_map! { "obj_uuid" => A }),
        Op::Touch { id, face: 0 }
    );
    err("LLAgent", "requestTouch", llsd_map! { "obj_uuid" => A, "face" => 1.5 });
    err("LLAgent", "requestTouch", Llsd::new_map());
}

#[test]
fn names_and_autopilot() {
    assert!(matches!(
        ok("IbashoAgent", "names", llsd_map! { "ids" => vec![Llsd::from(A)] }),
        Op::Names { .. }
    ));
    err("IbashoAgent", "names", Llsd::new_map());
    let target = vec![Llsd::Real(256_100.5), Llsd::Integer(256_200), Llsd::Real(25.0)];
    assert_eq!(
        ok(
            "LLAgent",
            "startAutoPilot",
            llsd_map! { "target_global" => target, "stop_distance" => 1 }
        ),
        Op::AutoPilot {
            target: Place::Global([256_100.5, 256_200.0, 25.0]),
            stop_distance: 1.0,
            allow_flying: true,
            wait: 0.0
        }
    );
    err("LLAgent", "startAutoPilot", llsd_map! { "target_global" => vec![Llsd::Real(1.0)] });
    let nan = vec![Llsd::Real(1.0), Llsd::Real(f64::NAN), Llsd::Real(1.0)];
    err("LLAgent", "startAutoPilot", llsd_map! { "target_global" => nan });
}

#[test]
fn a_channel_prefix_on_channel_0_picks_the_channel() {
    let chat = |m: &str| ok("LLChatBar", "sendChat", llsd_map! { "message" => m });
    assert!(matches!(chat("/-7741 list"), Op::SendChat { channel: -7741, ref message, .. } if message == "list"));
    assert!(matches!(chat("/5hello"), Op::SendChat { channel: 5, ref message, .. } if message == "hello"));
    // not a prefix: said as it is
    assert!(matches!(chat("/me waves"), Op::SendChat { channel: 0, ref message, .. } if message == "/me waves"));
    assert!(matches!(chat("/99999999999 x"), Op::SendChat { channel: 0, .. }));
    // on another channel the text is left alone
    assert!(matches!(
        ok("LLChatBar", "sendChat", llsd_map! { "message" => "/5 x", "channel" => 3 }),
        Op::SendChat { channel: 3, .. }
    ));
    err("LLChatBar", "sendChat", llsd_map! { "message" => "/0 " });
}

#[test]
fn camera_params_follow_llsetcameraparams_ids_and_activate() {
    let Op::SetCameraParams(p) = ok(
        "LLAgent",
        "setCameraParams",
        llsd_map! {
            "camera_pos" => vec![Llsd::from(10), Llsd::from(20), Llsd::from(30)],
            "focus_pos" => vec![Llsd::from(11), Llsd::from(21), Llsd::from(31)],
            "camera_locked" => true,
            "focus_locked" => true,
        },
    ) else {
        panic!("camera")
    };
    assert_eq!(
        p,
        vec![
            (14, 10.0),
            (15, 20.0),
            (16, 30.0),
            (18, 11.0),
            (19, 21.0),
            (20, 31.0),
            (21, 1.0),
            (22, 1.0),
            (12, 1.0)
        ]
    );
    err("LLAgent", "setCameraParams", llsd_map! { "camera_pos" => vec![Llsd::from(1)] });
    err("LLAgent", "setCameraParams", llsd_map! { "distance" => "far" });
    assert_eq!(
        ok("LLAgent", "setFollowCamActive", llsd_map! { "active" => false }),
        Op::FollowCamActive(false)
    );
    assert_eq!(ok("LLAgent", "removeCameraParams", Llsd::new_map()), Op::RemoveCameraParams);
}

#[test]
fn find_takes_the_start_of_an_id() {
    assert_eq!(
        ok("IbashoObjects", "find", llsd_map! { "prefix" => "A0E0" }),
        Op::FindObjects { prefix: "a0e0".into() }
    );
    err("IbashoObjects", "find", llsd_map! { "prefix" => "zz" });
    err("IbashoObjects", "find", Llsd::new_map());
}

#[test]
fn follow_takes_the_leader() {
    assert_eq!(
        ok("LLAgent", "startFollowPilot", llsd_map! { "leader_id" => A }),
        Op::FollowPilot {
            leader: Uuid::parse_str(A).expect("uuid")
        }
    );
    err("LLAgent", "startFollowPilot", Llsd::new_map());
}

#[test]
fn a_walk_takes_region_coordinates_too() {
    let p = |x: f64| Llsd::Array(vec![Llsd::Real(x), Llsd::Integer(20), Llsd::Integer(25)]);
    assert_eq!(
        ok("LLAgent", "setAutoPilotTarget", llsd_map! { "position" => p(-10.0) }),
        Op::AutoPilotTarget(Place::Region([-10.0, 20.0, 25.0]))
    );
    // without a height, and waiting for the arrival
    let flat = |x: f64| Llsd::Array(vec![Llsd::Real(x), Llsd::Integer(20)]);
    assert_eq!(
        ok("LLAgent", "startAutoPilot", llsd_map! { "position" => flat(10.5), "wait" => 60 }),
        Op::AutoPilot {
            target: Place::Level([10.5, 20.0]),
            stop_distance: 0.5,
            allow_flying: true,
            wait: 60.0
        }
    );
    err("LLAgent", "startAutoPilot", llsd_map! { "position" => flat(5000.0) });
    err("LLAgent", "startAutoPilot", llsd_map! { "position" => flat(1.0), "wait" => 1000 });
    err("LLAgent", "startAutoPilot", llsd_map! { "position" => p(5000.0) });
    err(
        "LLAgent",
        "startAutoPilot",
        llsd_map! { "position" => p(1.0), "target_global" => p(1.0) },
    );
}

#[test]
fn a_walk_takes_an_object_too() {
    let Op::WalkTo(w) = ok("LLAgent", "startAutoPilot", llsd_map! { "object" => " Charger ", "wait" => 30 }) else {
        panic!("not a walk to an object");
    };
    assert_eq!((w.object.as_str(), w.dist, w.wait), ("Charger", 64.0, 30.0));
    err("LLAgent", "startAutoPilot", llsd_map! { "object" => " " });
    let at = Llsd::Array(vec![Llsd::Real(1.0); 3]);
    err("LLAgent", "startAutoPilot", llsd_map! { "object" => "Charger", "position" => at });
}

#[test]
fn probes_are_bounded_pairs() {
    let pair = Llsd::Array(vec![Llsd::Real(1.5), Llsd::Integer(2)]);
    assert_eq!(
        ok("IbashoAgent", "probeGround", llsd_map! { "points" => vec![pair.clone()] }),
        Op::ProbeGround {
            points: vec![[1.5, 2.0]],
            top: None,
            depth: 40.0
        }
    );
    err("IbashoAgent", "probeGround", llsd_map! {});
    err("IbashoAgent", "probeGround", llsd_map! { "points" => vec![Llsd::Integer(1)] });
    err("IbashoAgent", "probeGround", llsd_map! { "points" => vec![pair; MAX_PROBES + 1] });
}

#[test]
fn a_click_is_a_spot_of_the_picture() {
    let at = |x: i32, action: &str| llsd_map! { "x" => x, "y" => 180, "width" => 1280, "height" => 720, "action" => action };
    assert_eq!(
        ok("IbashoAgent", "clickAt", at(640, "sit")),
        Op::ClickAt(ClickArgs {
            at: [0.5, 0.25],
            action: ClickAction::Sit,
            shot: None
        })
    );
    // outside the picture, an action it doesn't have, no size
    err("IbashoAgent", "clickAt", at(1281, "touch"));
    err("IbashoAgent", "clickAt", at(1, "buy"));
    err("IbashoAgent", "clickAt", llsd_map! { "x" => 1, "y" => 1 });
    assert_eq!(shot_name(std::path::Path::new("/a/b/20261205-1.bmp")), "20261205-1");
}
