use super::*;
use crate::ops::{ChatKind, ImTarget};

const IN_WORLD: Gate = Gate {
    logged_in: true,
    linden_grid: false,
    scripted_agent_confirmed: false,
};

#[test]
fn unknown_and_unserved_ops_are_refused_by_the_allowlist() {
    let r = check_request("LLWindow", "keyDown", IN_WORLD).expect_err("refused");
    assert_eq!(r.rule, Rule::Allowlist);
    let r = check_request("IbashoAgent", "streamUI", IN_WORLD).expect_err("refused");
    assert_eq!((r.rule, r.reason.as_str()), (Rule::Allowlist, registry::NOT_IMPLEMENTED));
    assert_eq!(check_request("LLAgent", "requestTouch", IN_WORLD), Ok(()));
}

#[test]
fn before_login_only_startup_quit_settings_and_forwarding_pass() {
    let out = Gate::default();
    for (p, o) in [
        ("LLStartUp", "postStartupState"),
        ("LLAppViewer", "forceQuit"),
        ("LLViewerControl", "get"),
        ("LLViewerControl", "set"),
        ("LLNotifications", "forward"),
        ("IbashoAgent", "messages"),
    ] {
        assert_eq!(check_request(p, o, out), Ok(()), "{p} {o}");
    }
    for (p, o) in [("LLChatBar", "sendChat"), ("IbashoIM", "send"), ("LLAgent", "getID")] {
        assert_eq!(check_request(p, o, out).expect_err("refused").rule, Rule::Login, "{p} {o}");
    }
}

#[test]
fn a_linden_grid_needs_the_scripted_agent_confirmation() {
    let sl = Gate {
        logged_in: true,
        linden_grid: true,
        scripted_agent_confirmed: false,
    };
    assert_eq!(check_request("LLChatBar", "sendChat", sl).expect_err("refused").rule, Rule::Gate);
    assert_eq!(check_request("LLAppViewer", "requestQuit", sl), Ok(()));
    let confirmed = Gate {
        scripted_agent_confirmed: true,
        ..sl
    };
    assert_eq!(check_request("LLChatBar", "sendChat", confirmed), Ok(()));
}

#[test]
fn messages_are_channel_0_chat_and_ims() {
    let chat = |channel| Op::SendChat {
        message: "x".into(),
        channel,
        kind: ChatKind::Normal,
    };
    assert!(counts_as_message(&chat(0)));
    assert!(!counts_as_message(&chat(-5)));
    assert!(counts_as_message(&Op::ImSend {
        message: "x".into(),
        to: ImTarget::Agent(uuid::Uuid::new_v4())
    }));
    assert!(!counts_as_message(&Op::Stand));
}

#[test]
fn refusals_answer_and_post_like_ibasho() {
    let r = check_request("LLWindow", "keyDown", IN_WORLD).expect_err("refused");
    let reply = r.reply();
    assert!(reply.get("refused").as_bool());
    assert_eq!(reply.get("rule"), &Llsd::from("allowlist"));
    assert!(reply.has("error"));
    let ev = r.event();
    assert_eq!(ev.get("event"), &Llsd::from("refused"));
    assert_eq!(ev.get("what"), &Llsd::from("LLWindow keyDown"));
}

#[test]
fn settings_reads() {
    assert_eq!(check_get("CurrentGrid"), Ok(()));
    assert_eq!(check_get("IbashoMaxPayment"), Ok(()));
    assert_eq!(check_get("UserLoginInfo").expect_err("secret").rule, Rule::Settings);
    assert_eq!(check_get("userlogininfo").expect_err("secret").rule, Rule::Settings);
    assert_eq!(check_get("DebugSomething").expect_err("unknown").rule, Rule::Settings);
}

#[test]
fn the_message_cap_only_goes_down() {
    assert_eq!(
        check_set(MESSAGE_CAP, &Llsd::Integer(100), 3000, 42),
        Ok(SettingChange::MessageCap(100))
    );
    // the daemon sets its own config's value; higher than ours keeps ours
    assert_eq!(
        check_set(MESSAGE_CAP, &Llsd::Integer(9000), 3000, 42),
        Ok(SettingChange::MessageCap(3000))
    );
    for bad in [Llsd::Integer(0), Llsd::Real(2.5), Llsd::from("100")] {
        assert!(check_set(MESSAGE_CAP, &bad, 3000, 42).is_err());
    }
}

#[test]
fn maturity_only_goes_down_to_a_real_rating() {
    assert_eq!(check_set(MATURITY, &Llsd::Integer(13), 3000, 21), Ok(SettingChange::Maturity(13)));
    assert!(check_set(MATURITY, &Llsd::Integer(42), 3000, 21).is_err());
    assert!(check_set(MATURITY, &Llsd::Integer(20), 3000, 42).is_err());
}

#[test]
fn spending_caps_are_taken_and_ignored_and_the_switches_are_the_persons() {
    assert_eq!(
        check_set("IbashoMaxPayment", &Llsd::Integer(100), 3000, 42),
        Ok(SettingChange::Ignored(Llsd::Integer(100)))
    );
    assert!(check_set("IbashoMaxPayment", &Llsd::Integer(-1), 3000, 42).is_err());
    for key in [ALLOW_LAND, ALLOW_CURRENCY, SPECTATOR, CURRENT_GRID] {
        assert!(check_set(key, &Llsd::Boolean(true), 3000, 42).is_err(), "{key}");
    }
}

#[test]
fn the_daemons_connect_time_sets_pass_quietly_only_with_the_safe_value() {
    assert!(check_set("BrowserFileAccessFromFileUrls", &Llsd::Boolean(false), 3000, 42).is_ok());
    assert!(check_set("BrowserFileAccessFromFileUrls", &Llsd::Boolean(true), 3000, 42).is_err());
    assert!(check_set("KeepConversationLogTranscripts", &Llsd::Integer(0), 3000, 42).is_ok());
    assert!(check_set("IbashoIdleFPS", &Llsd::Real(2.0), 3000, 42).is_ok());
    assert!(check_set("IbashoIdleFPS", &Llsd::from("C:/x"), 3000, 42).is_err());
    assert!(check_set("ExternalEditor", &Llsd::from("cmd.exe"), 3000, 42).is_err());
}
