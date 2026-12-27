//! The agent bridge's rules, enforced in the viewer whatever the client
//! (docs/agent-bridge-plan.md §5). Pure: the viewer hands in its state.
//!
//! - Only the ops of the registry pass, and only those BorAIlis serves.
//! - The login is the person's: until the avatar is in world only the
//!   startup, quit, notification-forwarding and settings ops pass.
//! - On a Linden Lab grid nothing else passes until the person confirmed in
//!   Preferences that the account is flagged as a scripted agent (Linden
//!   Lab's Scripted Agent policy). The bridge cannot change that setting.
//! - Local chat on channel 0 and IMs count toward a daily message cap
//!   (Second Life time), 3,000 by default, under Linden Lab's 5,000 a day
//!   for scripted agents. The bridge may only lower the cap.
//! - No money caps (decided): the agent spends what the account holds.
//! - Settings: a short list, never one that names a file, a program, a page
//!   or the login.

use crate::ops::Op;
use crate::ops::world::WorldOp;
use crate::registry;
use aurora_llsd::Llsd;

/// What the viewer tells the rules about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gate {
    pub logged_in: bool,
    pub linden_grid: bool,
    pub scripted_agent_confirmed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Not an op BorAIlis has, or not one it serves yet.
    Allowlist,
    /// Before the avatar is in world.
    Login,
    /// A Linden Lab grid without the scripted-agent confirmation.
    Gate,
    /// The daily message cap.
    Messages,
    /// A setting the bridge may not read or change, or not that way.
    Settings,
    /// A file outside the sandbox.
    Files,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Rule::Allowlist => "allowlist",
            Rule::Login => "login",
            Rule::Gate => "gate",
            Rule::Messages => "messages",
            Rule::Settings => "settings",
            Rule::Files => "files",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub rule: Rule,
    /// Ibasho's `refused` event's `what`: the op, or the thing refused.
    pub what: String,
    pub reason: String,
}

impl Refusal {
    fn new(rule: Rule, what: impl Into<String>, reason: impl Into<String>) -> Refusal {
        Refusal {
            rule,
            what: what.into(),
            reason: reason.into(),
        }
    }

    /// The answer: `{error, refused: true, rule}`, like Ibasho's daemon's.
    pub fn reply(&self) -> Llsd {
        let mut m = crate::request::error(self.reason.clone());
        m.insert("refused", true);
        m.insert("rule", self.rule.name());
        m
    }

    /// `{event: "refused", what, reason}` on IbashoEvents.
    pub fn event(&self) -> Llsd {
        let mut m = Llsd::new_map();
        m.insert("event", "refused");
        m.insert("what", self.what.clone());
        m.insert("reason", self.reason.clone());
        m
    }
}

/// Ops that pass before login or behind the Linden Lab gate.
fn passes_before_login(pump: &str, op: &str) -> bool {
    matches!(
        (pump, op),
        ("LLStartUp", _)
            | ("LLAppViewer", _)
            | ("LLViewerControl", "get" | "set")
            | ("LLNotifications", "forward")
            | ("IbashoAgent", "messages")
    )
}

/// The first check, before the arguments are read.
pub fn check_request(pump: &str, op: &str, gate: Gate) -> Result<(), Refusal> {
    let what = format!("{pump} {op}");
    match registry::lookup(pump, op) {
        None => {
            return Err(Refusal::new(
                Rule::Allowlist,
                what,
                format!("{pump} {op} is not an op the agent bridge has"),
            ));
        }
        Some(false) => return Err(Refusal::new(Rule::Allowlist, what, registry::NOT_IMPLEMENTED)),
        Some(true) => {}
    }
    if passes_before_login(pump, op) {
        return Ok(());
    }
    if !gate.logged_in {
        return Err(Refusal::new(
            Rule::Login,
            what,
            "the avatar isn't in world yet; logging in is the person's",
        ));
    }
    if gate.linden_grid && !gate.scripted_agent_confirmed {
        return Err(Refusal::new(
            Rule::Gate,
            what,
            "this is a Linden Lab grid and the person hasn't confirmed in Preferences that this account is \
             flagged as a scripted agent",
        ));
    }
    Ok(())
}

/// Whether an op is a message toward the daily cap (Ibasho's
/// MESSAGE_OPS: local chat on channel 0 and IMs; other channels don't).
pub fn counts_as_message(op: &Op) -> bool {
    match op {
        Op::SendChat { channel, .. } => *channel == 0,
        Op::ImSend { .. } => true,
        // offers and requests travel as IMs too
        Op::World(w) => matches!(
            w,
            WorldOp::Conference { message: Some(_), .. }
                | WorldOp::OfferFriendship { .. }
                | WorldOp::OfferTeleport { .. }
                | WorldOp::RequestTeleport { .. }
        ),
        _ => false,
    }
}

// ---- settings ----

/// The bridge's own settings Ibasho's daemon reads and sets.
pub const MESSAGE_CAP: &str = "IbashoMaxMessagesPerDay";
pub const SPECTATOR: &str = "IbashoSpectator";
pub const ALLOW_LAND: &str = "IbashoAllowLandBuy";
pub const ALLOW_CURRENCY: &str = "IbashoAllowCurrencyBuy";
pub const MATURITY: &str = "PreferredMaturity";
pub const CURRENT_GRID: &str = "CurrentGrid";
/// The vertical field of view in radians (Ibasho's `fov`), read only.
pub const CAMERA_ANGLE: &str = "CameraAngle";
/// The draw distance in metres, read only (Ibasho's overhead reads it).
pub const DRAW_DISTANCE: &str = "RenderFarClip";

/// Ibasho's spending caps. BorAIlis has none (decided): a `set` is taken
/// and its value reported back, but limits nothing, so Ibasho's daemon,
/// which sets them at connect, needs no change.
pub const IGNORED_CAPS: &[&str] = &["IbashoMaxPayment", "IbashoMaxSessionSpend", "IbashoMaxUploadCost"];

/// Settings Ibasho's daemon sets that BorAIlis doesn't have (yet), taken
/// and ignored when their value is the safe one, so the daemon's
/// connect-time setup posts no refusals. `None`: any number.
pub const QUIET_SETS: &[(&str, Option<bool>)] = &[
    ("BrowserFileAccessFromFileUrls", Some(false)),
    ("LogNearbyChat", Some(false)),
    ("KeepConversationLogTranscripts", Some(false)),
    // server settings, for the idle frame rate phase
    ("IbashoMaxFPS", None),
    ("IbashoIdleFPS", None),
    ("IbashoIdleAfter", None),
    ("IbashoTextureBudget", None),
    ("IbashoTrimMemory", None),
];

/// What a `set` may do, decided before the viewer applies it.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingChange {
    /// Lower the daily message cap.
    MessageCap(u32),
    /// Lower the maturity preference (13, 21, 42).
    Maturity(u8),
    /// Taken and reported back, no effect.
    Ignored(Llsd),
}

/// Never readable, whatever asks (Ibasho's SECRET_SETTINGS).
const SECRET: &[&str] = &["UserLoginInfo"];

pub fn check_get(key: &str) -> Result<(), Refusal> {
    let what = format!("LLViewerControl get {key}");
    if SECRET.iter().any(|s| s.eq_ignore_ascii_case(key)) {
        return Err(Refusal::new(Rule::Settings, what, format!("{key} is never readable")));
    }
    let known = [
        MESSAGE_CAP,
        SPECTATOR,
        ALLOW_LAND,
        ALLOW_CURRENCY,
        MATURITY,
        CURRENT_GRID,
        CAMERA_ANGLE,
        DRAW_DISTANCE,
    ];
    if known.contains(&key) || IGNORED_CAPS.contains(&key) || QUIET_SETS.iter().any(|(k, _)| *k == key) {
        return Ok(());
    }
    Err(Refusal::new(
        Rule::Settings,
        what,
        format!("{key} is not a setting the agent bridge exposes"),
    ))
}

fn whole(v: &Llsd) -> Option<i64> {
    match v {
        Llsd::Integer(i) => Some(*i as i64),
        Llsd::Real(r) if r.is_finite() && r.fract() == 0.0 => Some(*r as i64),
        _ => None,
    }
}

/// A `set`: what it may do, given the current message cap and maturity.
pub fn check_set(key: &str, value: &Llsd, message_cap: u32, maturity: u8) -> Result<SettingChange, Refusal> {
    let what = format!("LLViewerControl set {key}");
    let refuse = |reason: String| Err(Refusal::new(Rule::Settings, what.clone(), reason));
    if key == MESSAGE_CAP {
        return match whole(value) {
            Some(n) if n >= 1 && n <= message_cap as i64 => Ok(SettingChange::MessageCap(n as u32)),
            Some(n) if n > message_cap as i64 => Ok(SettingChange::MessageCap(message_cap)),
            _ => refuse(format!(
                "{key} takes a whole number from 1 to {message_cap}; only the person raises it"
            )),
        };
    }
    if key == MATURITY {
        return match whole(value) {
            Some(n @ (13 | 21 | 42)) if n <= maturity as i64 => Ok(SettingChange::Maturity(n as u8)),
            _ => refuse(format!("{key} takes 13, 21 or 42, at most the current {maturity}")),
        };
    }
    if IGNORED_CAPS.contains(&key) {
        return match whole(value) {
            Some(n) if n >= 0 => Ok(SettingChange::Ignored(value.clone())),
            _ => refuse(format!("{key} takes a whole number")),
        };
    }
    if let Some((_, want)) = QUIET_SETS.iter().find(|(k, _)| *k == key) {
        let fits = match want {
            Some(b) => matches!(value, Llsd::Boolean(v) if v == b) || whole(value) == Some(*b as i64),
            None => matches!(value, Llsd::Integer(_) | Llsd::Real(_)),
        };
        if fits {
            return Ok(SettingChange::Ignored(value.clone()));
        }
        return refuse(format!("{key} can't be set that way from the agent bridge"));
    }
    if [SPECTATOR, ALLOW_LAND, ALLOW_CURRENCY, CURRENT_GRID, CAMERA_ANGLE].contains(&key) {
        return refuse(format!("{key} is the person's to change"));
    }
    refuse(format!("{key} is not a setting the agent bridge can change"))
}

#[cfg(test)]
mod tests;
