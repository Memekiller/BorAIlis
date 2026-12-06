use super::*;
use crate::fake_client::FakeClient;
use aurora_llsd::llsd_map;
use std::time::Duration;

const IN_WORLD: Gate = Gate {
    logged_in: true,
    linden_grid: false,
    scripted_agent_confirmed: false,
};

fn temp_paths() -> Paths {
    let dir = std::env::temp_dir().join(format!("borailis-bridge-{}", uuid::Uuid::new_v4()));
    Paths::under(&dir.join("c"), &dir.join("d"))
}

fn pair(settings: BridgeSettings) -> (Bridge, FakeClient) {
    let mut bridge = None;
    let client = FakeClient::connect(|make| {
        bridge = Some(Bridge::with_link(settings, BridgeState::default(), temp_paths(), make).expect("bridge"));
    });
    (bridge.expect("made"), client)
}

/// Poll until something passes the rules or `n` polls went by.
fn poll_some(b: &mut Bridge, gate: Gate) -> Vec<Incoming> {
    for _ in 0..200 {
        let got = b.poll(gate, 16);
        if !got.is_empty() {
            return got;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Vec::new()
}

/// Let the bridge read whatever is pending (answers go out from `poll`).
fn settle(b: &mut Bridge, gate: Gate) {
    for _ in 0..40 {
        b.poll(gate, 64);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_daemons_connect_sequence_works() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    assert!(!c.command_pump.is_empty());
    let apis = c.command("getAPIs", Llsd::new_map());
    let listen = c.command(
        "listen",
        llsd_map! { "source" => "IbashoEvents", "listener" => "ibasho_IbashoEvents" },
    );
    let api = c.command("getAPI", llsd_map! { "api" => "IbashoAgent" });
    settle(&mut b, Gate::default());
    assert!(c.answer(apis).expect("answer").has("IbashoAgent"));
    assert!(c.answer(listen).expect("answer").get("status").as_bool());
    let ops = c.answer(api).expect("answer");
    assert!(ops.get("ops").as_array().iter().any(|o| o.get("name") == &Llsd::from("move")));
    assert!(b.listening("IbashoEvents"));
}

#[test]
fn before_login_requests_are_refused_with_a_refused_event() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    let l = c.command("listen", llsd_map! { "source" => "IbashoEvents", "listener" => "l" });
    let id = c.post("LLChatBar", llsd_map! { "op" => "sendChat", "message" => "hi" });
    settle(&mut b, Gate::default());
    assert!(c.answer(l).is_some());
    let a = c.answer(id).expect("answer");
    assert!(a.get("refused").as_bool());
    assert_eq!(a.get("rule"), &Llsd::from("login"));
    let ev = c.event("IbashoEvents").expect("event");
    assert_eq!(ev.get("event"), &Llsd::from("refused"));
}

#[test]
fn served_ops_pass_bad_arguments_and_unserved_ops_are_answered() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    let good = c.post("LLAgent", llsd_map! { "op" => "getID" });
    let got = poll_some(&mut b, IN_WORLD);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].op, Op::GetId);
    b.answer(&got[0].ticket, llsd_map! { "id" => "x" });
    assert_eq!(c.answer(good).expect("answer").get("id"), &Llsd::from("x"));

    let bad = c.post("LLAgent", llsd_map! { "op" => "requestTouch" });
    let unserved = c.post("IbashoAgent", llsd_map! { "op" => "pay", "to" => "x", "amount" => 1 });
    let no_op = c.post("LLAgent", llsd_map! { "nope" => 1 });
    settle(&mut b, IN_WORLD);
    assert!(c.answer(bad).expect("answer").has("error"));
    assert_eq!(
        c.answer(unserved).expect("answer").get("error"),
        &Llsd::from(registry::NOT_IMPLEMENTED)
    );
    assert!(c.answer(no_op).expect("answer").has("error"));
}

#[test]
fn the_message_cap_refuses_past_the_days_count() {
    let (mut b, mut c) = pair(BridgeSettings {
        max_messages_per_day: 1,
        ..Default::default()
    });
    c.post("LLChatBar", llsd_map! { "op" => "sendChat", "message" => "one" });
    let got = poll_some(&mut b, IN_WORLD);
    assert_eq!(got.len(), 1);
    b.record_message();
    // another channel isn't a message; channel 0 is
    let other = c.post("LLChatBar", llsd_map! { "op" => "sendChat", "message" => "x", "channel" => 5 });
    assert_eq!(poll_some(&mut b, IN_WORLD).len(), 1);
    b.answer(
        &Ticket {
            reply: Some(c.reply_pump.clone()),
            reqid: Llsd::Integer(other),
        },
        Llsd::new_map(),
    );
    let two = c.post("LLChatBar", llsd_map! { "op" => "sendChat", "message" => "two" });
    settle(&mut b, IN_WORLD);
    assert_eq!(c.answer(two).expect("answer").get("rule"), &Llsd::from("messages"));
    assert_eq!(b.messages().get("left"), &Llsd::Integer(0));
}

#[test]
fn the_message_cap_only_goes_down() {
    let (mut b, _c) = pair(BridgeSettings::default());
    b.lower_message_cap(10);
    b.lower_message_cap(5000);
    assert_eq!(b.settings.max_messages_per_day, 10);
}

#[test]
fn events_go_only_to_pumps_listened_to() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    b.emit(Event::StartupState("STATE_STARTED"));
    let l = c.command("listen", llsd_map! { "source" => "StartupState", "listener" => "s" });
    settle(&mut b, Gate::default());
    assert!(c.answer(l).is_some());
    b.emit(Event::StartupState("STATE_LOGIN_WAIT"));
    // only the one posted after listening arrives
    assert_eq!(c.event("StartupState").expect("event").get("str"), &Llsd::from("STATE_LOGIN_WAIT"));
}

#[test]
fn a_closed_client_closes_the_bridge() {
    let (mut b, c) = pair(BridgeSettings::default());
    c.hang_up();
    for _ in 0..200 {
        b.poll(IN_WORLD, 4);
        if b.is_closed() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("not closed");
}

#[test]
fn unserved_ops_are_answered_without_a_refused_event() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    let l = c.command("listen", llsd_map! { "source" => "IbashoEvents", "listener" => "l" });
    let id = c.post("IbashoAgent", llsd_map! { "op" => "parcel" });
    let bad = c.post("LLWindow", llsd_map! { "op" => "keyDown" });
    settle(&mut b, IN_WORLD);
    assert!(c.answer(l).is_some());
    assert_eq!(c.answer(id).expect("answer").get("error"), &Llsd::from(registry::NOT_IMPLEMENTED));
    assert!(c.answer(bad).expect("answer").get("refused").as_bool());
    // the only refused event is LLWindow's
    let ev = c.event("IbashoEvents").expect("event");
    assert_eq!(ev.get("what"), &Llsd::from("LLWindow keyDown"));
}

#[test]
fn notifications_go_to_the_forward_pump_once_listened_to() {
    let (mut b, mut c) = pair(BridgeSettings::default());
    let l = c.command("listen", llsd_map! { "source" => "IbashoNotify", "listener" => "n" });
    let f = c.post(
        "LLNotifications",
        llsd_map! { "op" => "forward", "channel" => "Visible", "pump" => "IbashoNotify" },
    );
    let bad = c.command("listen", llsd_map! { "source" => "LoginProgress", "listener" => "x" });
    settle(&mut b, Gate::default());
    assert!(c.answer(l).expect("answer").get("status").as_bool());
    assert!(c.answer(f).is_some());
    assert!(!c.answer(bad).expect("answer").get("status").as_bool());
    assert!(b.forwarding_notifications());
    b.emit_notification(llsd_map! { "id" => "x", "name" => "ScriptDialog" });
    assert_eq!(c.event("IbashoNotify").expect("event").get("name"), &Llsd::from("ScriptDialog"));
}
