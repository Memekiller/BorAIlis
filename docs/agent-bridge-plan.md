# BorAIlis agent bridge: Phase 1 plan

Status: scoping only, no code yet. Branch `feat/agent-bridge`, based on Aurora
`origin/main` at `8b0ba80e5`.

BorAIlis is a permanent downstream fork of Aurora Viewer. It adds an opt-in
**agent bridge** that lets a local program drive the avatar using Ibasho's
op names, arguments and event shapes, so Ibasho's MIT-licensed Python tooling
(daemon, MCP server, keeper, hearing) can drive BorAIlis with few or no
changes. With the bridge off, the viewer must behave exactly as Aurora does
today.

Reference: Ibasho at `../ibasho` (`viewer/README.md`, `docs/api.md`,
`docs/safety.md`, `src/ibasho/leap.py`, `stub.py`, `daemon.py`,
`policy.py`). Ibasho's viewer patches are LGPL 2.1 C++ against Linden Lab's
viewer. We use them as a reference for behaviour only and write the Rust
code from scratch.

## 0. Summary of the recommendations

| Question | Recommendation |
|---|---|
| Transport | **Real LEAP**: the viewer spawns `--leap CMD` as a child process and exchanges length-prefixed LLSD frames over stdio, as Linden Lab's `LLLeap` does. Ibasho's `stub.py` runs unchanged as the child, and it already relays to the daemon over its token-checked TCP link. BorAIlis opens no listening socket. |
| Where it lives | A new crate, `crates/borailis-bridge`, holds the protocol, op parsing, policy, counters and the spectator/idle state. A thin adapter module, `crates/aurora-viewer/src/borailis/`, turns parsed ops into `App` calls and world events into bridge events. Both sit behind the `borailis` cargo feature. |
| Main loop | The LEAP I/O runs on two plain threads (stdin reader, stdout writer) connected by bounded crossbeam channels. Once per frame `App` drains a bounded number of requests next to `pump_network_events` and pushes events without blocking. Nothing in the frame waits on the child. |
| Hooks into Aurora | About 8 small hooks, each behind `#[cfg(feature = "borailis")]` and marked `// BORAILIS:`, all listed in `docs/borailis-hooks.md` (§4.3). |
| Safety | Enforced inside the viewer at `App::send_from`, the single choke point that every `NetCommand` already goes through (and the one RLVa uses). This covers the UI and the bridge alike, the same way Ibasho's limits work. |
| MVP | LEAP handshake and command pump, `IbashoEvents` (chat, im, move_done, refused), `IbashoIM send`, `LLChatBar sendChat`, `IbashoAgent people`, `IbashoObjects nearby`/`get`, `IbashoAgent move`/`stop`, `LLAgent requestTeleport`/`requestSit`/`requestStand`/`requestTouch`/`getPosition`, a minimal `LLViewerControl get`, and `StartupState`. Section 6 has the details. |

## 1. Constraints that shape the design

From Aurora's `AGENTS.md` and `TRADEMARKS.md`:

- **Agents never log in to a grid or handle credentials.** The person logs
  in. The bridge never sees the login. Like Ibasho, it refuses everything
  except the startup/quit pumps until the avatar is in world, and it never
  exposes `UserLoginInfo` or the login pumps.
- **Firestorm parity on the wire.** The bridge sends nothing new to the
  grid. Every op reuses an existing `NetCommand` path, so messages, rates
  and capabilities stay exactly as Aurora sends them today.
- **No data of our own in shared places.** The bridge writes only what a
  resident could type or click. It adds no markers, channels or hidden
  fields.
- **Creators' permissions.** Any op that exposes asset ids (`IbashoObjects`
  texture ids, `wearables`, `readNotecard`, inventory) goes through
  `world::inventory::actions::*` / `asset_ids`, exactly as the windows do.
  The AGENTS.md "No side route" rule names "the scripting bridge", and this
  bridge is one.
- **RLVa.** Bridge ops go through `App::send` → `world.rlva_send_boundary`,
  so an RLVa-restricted avatar stays restricted when an agent drives it.
- **Trademarks.** A modified version uses its own name and icon, and keeps
  Aurora's copyright and licence notices, including those in About.
  Branding is a later phase (§8), but the plan reserves space for it.
- **Ported behaviour keeps its notices.** The LEAP framing and command-pump
  behaviour follow `indra/llcommon/llleap.cpp` and `llleaplistener.cpp`
  (LGPL 2.1). Any file that follows them opens with the copyright block
  AGENTS.md describes (`ui/about/notice.rs` checks for it). Ibasho's Python
  is MIT, so if we copy anything from it, its notice comes too. The plan is
  to copy nothing.

Fork constraints you gave (taken from the pasted block in your request):

- A separate crate, the fewest and smallest possible hooks behind a
  `borailis` feature, every hook marked `// BORAILIS:`, branding kept in one
  place, and `docs/borailis-hooks.md` listing every touched upstream file.
- **Name collision to avoid.** Aurora already has a "bridge": Firestorm's
  LSL scripting bridge (`world/bridge.rs`, `app/bridge.rs`,
  `aurora-net/src/bridge*`, `NetCommand::Bridge`). In code and docs ours is
  always the **agent bridge** (`borailis_bridge`, `App::agent_bridge`),
  never plain "bridge".
- **Downstream only.** Nothing here goes upstream, so the upstream PR flow
  in AGENTS.md §8–9 (issue board, merge queue, wiki page table) does not
  apply. New guides under `docs/` are not added to `build-wiki.ps1`,
  because that would be one more hook. The upstream tracking of
  `feat/agent-bridge` is removed so that a bare `git push` cannot reach
  Aurora.

## 2. Ibasho surface → Aurora capability

Legend. **Have**: Aurora already does it, and the adapter only translates.
**Partial**: the protocol side exists but some glue is missing.
**Missing**: needs new viewer code. Rough sizes: **S** ≤ ½ day, **M** 1–3
days, **L** > 3 days. Paths are relative to `crates/`. `App` means
`aurora-viewer/src/app.rs`, `NC` means `aurora_net::NetCommand` and `NE`
means `aurora_net::NetEvent` (both in `aurora-net/src/types.rs`).

The Ibasho tooling uses two kinds of API, and the bridge has to serve both:
Ibasho's own pumps (`Ibasho*`) and the stock Linden Lab pumps it calls
(`LLAgent`, `LLChatBar`…). Section 2.6 lists the stock ones.

### 2.1 Events (`IbashoEvents` pump and the stock event pumps)

| Event | Shape (Ibasho) | Aurora source | State |
|---|---|---|---|
| `im` | `dir, session_id, session_type, session_name, from_id/from \| to_id, message, offline, dialog, timestamp` | `NE::InstantMessage`, `SessionStarted`/`SessionAgents`, after the mute and anti-spam filters (`world/anti_spam.rs`, `world/blocking.rs`). Outgoing IMs are captured at `App::send_from` (`NC::SendIm`) | Have, S |
| `object_im` | `object_id, owner_id, from, message, slurl` | `NE::InstantMessage` with the object-IM dialog (`world/notifications.rs` already handles it) | Have, S |
| `chat` (stock `LLChat` pump) | `from, from_id, message, chat_type, source` | `NE::Chat`, after the mute and anti-spam filters, and `NE::NearbyTyping` for chat types 4/5 | Have, S |
| `money` | `balance, amount, type, source_id, dest_id, dir, item, desc` | `NE::Balance`, `NE::MoneyTransaction` (`app/money_tracker.rs`) | Have, S |
| `object_created` | `id, local_id, pos, requested, modify_error?` | `NE::ObjectUpdates` with the create-selected flag; `build::` already matches its own new prims | Partial, M |
| `object_properties` | properties map | `NE::ObjectProperties` (Family and full) | Have, S |
| `move_done` | `id, reason, secs, moved, pos, region, heading, sitting, flying` | New: emitted by the bridge's move controller (§2.5) | Missing, S (with `move`) |
| `refused` | `what, reason` | New: the policy module (§5) | Missing, S |
| `teleport` (stock `LLTeleport`) | `{success, reason?}` | `NE::TeleportFinished` / `TeleportFailed` / `TeleportAccessBlocked` | Have, S |
| `autopilot` (stock `LLAutopilot`) | `{success}` | `autopilot.rs` end of travel | Partial, S |
| `StartupState` (stock) | `{str: "STATE_STARTED" …}` | `App::screen` changes (`Screen::Loading` → in world, the login screen). Only the states the daemon checks are mapped (`STATE_LOGIN_WAIT`, `STATE_STARTED`, the login-screen set) | Partial, S |
| `notify` (stock `LLNotifications forward`) | `id, name, type, message, form, time` | `world/notifications.rs` and the notification centre. Aurora's notifications are not named after Linden Lab's XUI templates, so a name map is needed (`ScriptDialog`, `OfferFriendship`, `TeleportOffered`…) | Partial, M |

### 2.2 `IbashoIM`

| Op | Aurora | State |
|---|---|---|
| `send {message, to \| group_id \| session_id}` → `{session_id}` | `NC::SendIm`; group/conference sessions through `NC::ChatSession` and wait for `NE::SessionStarted` (≤20 s); `world/open_ims.rs` owns the sessions. Long lines are split by `aurora-net/src/message_split.rs` | Have, S |
| `sessions` | `world/open_ims.rs` | Have, S |
| `history {session_id, count}` | `world/direct_history.rs`, chat log | Have, S |
| `markRead`, `leave` | open IMs' unread state; leaving uses `NC::ChatSession` | Have, S |
| `conference {ids, message?}` | the existing conference start path (`demo_conference.rs` exercises it) | Have, S |

### 2.3 `IbashoObjects`

| Op | Aurora | State |
|---|---|---|
| `nearby {dist, limit, fetch, timeout, attachments, query?}` | `world/objects.rs` (roots, positions, flags, click action, hover text) plus `RequestObjectPropertiesFamily` for names, owners, permissions and sale info (`aurora-net/src/session.rs`, `session/build_cmds.rs::parse_family`). Missing pieces: a 20/s throttle and a 5-minute property cache owned by the bridge | Partial, M |
| `get {ids, fetch, children, full, timeout}` | the same; `full` does a brief select/deselect with `BuildCmd::Select`/`Deselect` | Partial, M |
| `find {prefix}` | scan of `world/objects.rs` | Have, S |
| `request {ids}` | `RequestObjectPropertiesFamily` → `object_properties` events | Have, S |
| `select`, `deselect`, `selection` | `BuildCmd::Select`/`Deselect` and the build tool's selection (`build::`) | Have, S |
| `buy {id, price}` | `NC::BuyObject` after `NC::RequestPayPrice`/properties; held to the spending caps (§5) | Have + policy, S |

### 2.4 `IbashoBuild`

| Op | Aurora | State |
|---|---|---|
| `create {shape, pos, scale, rot, …modify}` | `BuildCmd::Add(NewPrim)`, waiting for the create-selected update, then deselect | Partial, M |
| `modify {id(s), …}` | `BuildCmd::Transform`, `SetShape`, `SetMaterial`, `SetName`, `SetDescription`, `SetFlags`, plus the texture-entry writers the build floater uses. The key → command mapping is the bulk of the work | Partial, L |
| `duplicate`, `rez {item_id, pos}` | `BuildCmd::Duplicate`, `BuildCmd::RezInventory` (`aurora-net/src/inventory/rez.rs`) | Have, S |
| `link`, `unlink` | `BuildCmd::Link`, `Delink` | Have, S |
| `take`, `delete`, `returnObjects` | `BuildCmd::DeRez` with its destinations | Have, S |

### 2.5 `IbashoAgent`

| Op | Aurora | State |
|---|---|---|
| `balance` | `world` balance (`NE::Balance`), `NC::RequestBalance` | Have, S |
| `pay {to, amount, desc}` | `NC::PayResident` / `NC::PayObject` (`app/pay.rs`); caps in §5 | Have + policy, S |
| `give {to, item_id \| folder_id}` | `NC::OfferInventory` | Have, S |
| `attach`, `detach`, `attachPoints` | `NC::RezAttachments`, `NC::DetachAttachments`/`DetachObject`, attachment table in `aurora-net/src/objects.rs` | Have, S |
| `offerFriendship`, `offerTeleport`, `requestTeleport` | `NC::SendImDialog` (friendship), `NC::OfferTeleport`, lure-request IM dialog | Have, S |
| `joinGroup`, `leaveGroup`, `activateGroup` | `NC::JoinGroup`, `LeaveGroup`, `ActivateGroup` | Have, S |
| `setHome` | `NC::SetHomeLocation` | Have, S |
| `parcel` | `NE::AgentParcel`, `world/land.rs`, `ParcelVoiceInfo` | Have, S |
| `people {dist}` | the world's avatar list (full positions within draw distance) plus `NE::CoarseLocations` for coarse ones; voice `in_voice`/`speaking` from `aurora-voice` | Have, S |
| `friends`, `names` | `world` friends list, `NC::RequestNames`/`RequestDisplayNames` and the avatar name cache | Have, S |
| `findAvatars` | avatar picker in `aurora-net/src/land.rs` (capability, else `AvatarPickerRequest`) | Have, S |
| `profile`, `setProfile`, `setDisplayName` | `NC::RequestProfile` → `NE::AvatarProfile/Groups/Picks`; `NC::UpdateProfile`; `NC::SetDisplayName` | Have, S |
| `readNotecard {item_id}` | `NC::PreviewInventoryItem` → `NE::InventoryPreview`, with the copy-permission rule | Have, S |
| `findRegion` | `NC::MapNameRequest` → `NE::MapBlocks` (`world/worldmap.rs`) | Have, S |
| `findPlaces` | `NC::DirQuery` + `NC::ParcelInfoRequest` (`session_search.rs`) | Have, M |
| `textureStats` | `aurora-render` texture budget numbers; the shape will differ | Partial, M (low priority) |
| `upload`, `uploadMesh` | `NC::UploadAsset`, `QuoteMesh`, `UploadMesh` exist, but **these ops take local file paths**, which your rules forbid on the bridge (decision D1) | Refused for now |
| `wearables`, `createWearable`, `editWearable`, `rebake` | `NC::CreateInventoryWearable`, `SaveWearable`, `UploadBake`, appearance editor model | Partial, L |
| `move {forward, strafe, up, turn, secs, run, fly, face, wait}` / `stop` | `NetClient::set_controls(AgentControls)` and the movement module (`movement/`, `app/movement.rs`). Needs a bridge-owned "held keys" source merged into the per-frame controls, a turn rate and the `move_done` event. Scripts that take controls see these as keys, because they go through the same control flags | Missing glue, M |
| `probeGround {points, top, depth}` | terrain heights (`world` terrain) plus a downward ray against loaded objects (the scene pick already used by `click_pick.rs`) | Partial, M |
| `messages` | the bridge's own daily counter (§5) | Missing, S |
| `spectator`, `renderUI`, `streamUI`, `hideAvatars`, `getHidden` | spectator in §7. `renderUI` maps to the existing hide-UI toggle. `streamUI` and `hideAvatars` are local-only render filters (`derender.rs` is the closest relative) | spectator M; renderUI S; streamUI L; hideAvatars M |

### 2.6 Stock Linden Lab pumps that Ibasho's tooling calls

These are the ops that `policy.ALLOWED` lets through. The MVP needs the ones
marked ★.

| Pump / op | Aurora | State |
|---|---|---|
| `_command` `getAPIs`★, `getAPI`★, `ping`★, `getFeatures`, `getFeature`, `listen`★, `stoplistening`★ | the bridge crate itself (LEAP command pump) | Missing, S |
| `LLChatBar sendChat {message, channel, type}`★ | `App::send_local_chat` (app.rs). This path must **bypass Aurora's chat-bar commands** (`app/chat_commands.rs`), because a bridge line must never run a viewer command. RLVa redirection still applies | Have + guard, S |
| `LLAgent getPosition`★, `getID`★ | world agent state | Have, S |
| `LLAgent requestTeleport {regionname, x, y, z, skip_confirmation}`★ | `App::teleport_to_location`, `app/teleport_lookup.rs` (map name lookup first) | Have, S |
| `LLAgent requestSit {obj_uuid \| position}`★, `requestStand`★ | `NC::RequestSit`, `NC::OneShotControl(control::STAND_UP)` (both already RLVa-checked) | Have, S |
| `LLAgent requestTouch {obj_uuid, face}`★ | `NC::Touch` (`aurora-net/src/session/object_actions.rs`, `app/object_actions.rs`) | Have, S |
| `LLAgent startAutoPilot`, `stopAutoPilot`, `getAutoPilot`, `startFollowPilot` | `autopilot.rs`, `app/follow.rs` | Have, S |
| `LLAgent lookAt`, `getNearbyAvatarsList`, `getNearbyObjectsList`, `getAttachedObjectsList`, camera ops, `playAnimation`/`stopAnimation`, `getGroups` | `NC::LookAt`, the world lists, `camera/`, `NC::AgentAnimation` | Have, S–M |
| `LLNotifications forward`, `respond`, `cancel` | notification centre: forward = `notify` events; respond = press a named button | Partial, M |
| `LLViewerControl get`★ (only `CurrentGrid`, `PreferredMaturity`, the `Ibasho*` caps), `set`, `toggle` | the bridge's own settings plus a **mapped allowlist** of Aurora settings (graphics, volume, camera). Aurora does not use Linden Lab's setting names, so a translation table is needed | Partial, M |
| `LLStartUp postStartupState`★, `getStateTable` | App screen state | Have, S |
| `LLAppViewer requestQuit`, `forceQuit` | `App::confirm_exit` | Have, S |
| `LLInventory *`, `LLAppearance *`, `LLGesture *` | `world/inventory`, outfits (`aurora-net/src/outfits`), gestures | Have, M |
| `LLViewerWindow saveSnapshot {filename}` | snapshots exist, but **this writes a local file** (decision D1) | Refused for now |
| `UI getValue` (balance), `UI call World.EnvSettings` | balance; the local sky presets (`app/env_apply.rs`) | Have, S |
| `/rpc` (script editor JSON-RPC) | Aurora already has `aurora-editor-sync`, the same protocol over WebSocket on 127.0.0.1 | Have; the daemon's link-up needs checking, M, later |
| `LLWindow`, `LLFloaterReg`, `UI call` (other), `LLURLDispatcher`, `LLCommandDispatcher` | never served. They also fail your "no files, programs or URLs" rule | Refused |

**Overall.** Most ops are translation onto `NetCommand`s and world state that
Aurora already has. The real new work is: the LEAP layer, `move`/`move_done`,
the property throttle and cache for `nearby`/`get`, the `modify` key mapping,
the notification name map, the setting-name map, spectator mode, `streamUI`,
`hideAvatars`, and the policy layer.

## 3. Transport: LEAP vs a local socket

| | LEAP (child process, stdio) | Local socket (TCP or a Unix socket on loopback) |
|---|---|---|
| Ibasho compatibility | Exact. `stub.py` and `leap.py` work unchanged: handshake `{pump: <reply pump>, data: {command, features}}`, frames `<len>:<payload>`, viewer → child in binary LLSD with the `<? LLSD/Binary ?>\n` header, child → viewer in notation | The daemon would need a new connector |
| Attack surface | None added. The only peer is the process the person named on the command line | A listening port. It would need a token/challenge file, Origin checks and limits (`aurora-editor-sync` shows how much work that takes) |
| Restarts | The child (Ibasho's stub) already reconnects to the daemon itself, so the daemon can restart without the viewer | Native |
| Cost | `aurora-llsd` already reads and writes binary and notation (`binary::from_binary`/`to_binary`, `notation::from_notation`/`to_notation`). We add framing, the handshake and two threads | Similar, plus the auth layer |

**Recommendation: real LEAP.** It is the only option that needs zero changes
on Ibasho's side, and it adds no network listener to the viewer. Details:

- The child is started only when **both** of these hold: the command line
  carries `--leap "CMD"`, and the Preferences switch "Allow an agent to drive
  this viewer" is on (stored in the bridge's own settings file, which the
  bridge itself can never write). Without both, no child, no threads, no
  hooks doing anything: the behaviour is Aurora's.
- The child gets a clean environment plus `PATH`. On Windows it gets no
  console window, and it runs in the working directory Ibasho's
  `launch.leap_command` expects (Python's folder).
- Frames are capped at 64 MiB like Ibasho's and checked before allocation. A
  malformed frame closes the link and posts a log line. It never panics.
  The frame reader is a pure function, so a unit test feeds it random
  bytes. A real `fuzz/` target would add a hook to `fuzz/Cargo.toml`
  (a separate workspace), so it waits until after the MVP and goes in
  the hooks list if it is added.
- Replies echo `reqid`. Ops that Linden Lab never answers (`sendChat`,
  `startAutoPilot`, `requestTeleport`…) still answer `{}` when a `reply` pump
  is given, as Ibasho does. That is harmless for clients that ignore it.

## 4. Where it lives and how it touches the main loop

### 4.1 Crates and modules

```
crates/borailis-bridge/            new crate, no dependency on aurora-viewer
├─ src/lib.rs                      Bridge handle: start/stop, channels, public types
├─ src/leap/{frame,handshake,child}.rs   framing, the first message, process + I/O threads
├─ src/pumps.rs                    pump/op registry, getAPIs/getAPI help text
├─ src/ops/{im,objects,build,agent,stock}.rs   parse LLSD → typed Op enums (pure)
├─ src/events.rs                   typed Event → LLSD (Ibasho shapes)
├─ src/policy/{mod,money,messages,files,notifications,settings}.rs   pure rule checks
├─ src/counters.rs                 daily L$ and message counters (SL day), persisted
├─ src/idle.rs, src/spectator.rs   pure state machines
└─ src/settings.rs                 the bridge's own settings file
crates/aurora-viewer/src/borailis/ only with the feature: the App adapter
├─ mod.rs                          AgentBridge field type, per-frame drain
├─ dispatch.rs                     Op → App calls / NetCommand
├─ observe.rs                      NetEvent/world → Event
└─ ui.rs                           Preferences page, refusal notices (tr! keys)
crates/aurora-viewer/src/branding/ only with the feature: names, icons, About lines (§8)
```

The split keeps everything testable and fork-owned in the new crate: parsing,
policy, counters, framing and the state machines are all pure. The adapter
is the only code that sees `App`, and it lives in a folder upstream never
touches, so a rebase cannot conflict there.

### 4.2 Threads and the frame

- **Reader thread**: reads frames from the child's stdout and parses LLSD.
  The cheap, pure checks run here (op known, arguments well-formed), and a
  malformed request is refused with `{error}` straight away. Valid requests
  go into a bounded channel (`crossbeam_channel`, already a dependency; 256
  entries). When the channel is full, the request is answered
  `{error: "busy"}` instead of waiting.
- **Writer thread**: owns the child's stdin and serializes replies and
  events to binary LLSD. It has a bounded queue. If the child stops reading,
  events are dropped oldest-first and a single `refused {what: "events",
  reason: "client not reading"}` is posted once it drains.
- **Main thread**: right after `pump_network_events` (App, `app.rs`), the
  adapter drains requests within a time budget (about 1 ms, like the event
  budget there) and calls existing `App` methods. Ops that wait (`IbashoIM
  send` to a group, `create`, `nearby` with `fetch`) become **pending
  requests** in the adapter, resolved when their `NetEvent` arrives or their
  timeout passes. Nothing blocks the frame.
- **Events**: `observe.rs` is called from the event path with
  `&NetEvent` + `&World` *after* `world.apply`, so mutes, blocks and the
  anti-spam filter have already acted. It builds bridge events only for the
  pumps the client listens to, which costs nothing when nobody listens.

### 4.3 Hooks into upstream files (the complete planned list)

Each hook is one line or one small block behind
`#[cfg(feature = "borailis")]`, marked `// BORAILIS: <why>`, and listed in
`docs/borailis-hooks.md`.

| File | Hook |
|---|---|
| `Cargo.toml` (workspace) | add `crates/borailis-bridge` to `members` |
| `crates/aurora-viewer/Cargo.toml` | `borailis = ["dep:borailis-bridge"]`, and `borailis` in `default` so `check.ps1`, clippy and the tests build and lint it (otherwise the fork's code is never checked) |
| `crates/aurora-viewer/src/main.rs` or `lib.rs` | `#[cfg(feature = "borailis")] mod borailis; mod branding;` |
| `crates/aurora-viewer/src/cli.rs` | parse `--leap CMD` into a field (§3) |
| `crates/aurora-viewer/src/app.rs` | (a) the `agent_bridge` field on `App` and its construction; (b) the per-frame drain after `pump_network_events`; (c) `observe` call in the event path; (d) the policy guard at the top of `send_from` (§5); (e) the spectator guard at the top of `window_event` and `device_event` (§7); (f) the idle cap folded into the value `frame_cap` returns at its call site (§7) |
| `crates/aurora-viewer/src/ui/options/…` (Preferences page list) | one entry for the BorAIlis page |
| branding call sites | §8: the window title, About, the icon and the app-data folder names, each replaced by a call into `branding::` |

That is about 12 marked spots across 6 upstream files, plus the branding
ones. `app.rs` is big (about 29k lines) and changes often upstream. Keeping
each hook to one or two lines that call into `borailis::` keeps merge
conflicts trivial.

## 5. Safety rules enforced in the viewer

Ibasho's daemon enforces most of its rules in Python. Your requirement is
that the viewer enforces them itself. The policy module is pure
(`borailis-bridge/src/policy`), and it is applied at two points:

1. **At the bridge, per op, before dispatch.** It refuses ops outside the
   served list; ops with local paths (`upload`, `uploadMesh`,
   `saveSnapshot`); `LLWindow`, `LLFloaterReg`, `UI call` (except the sky),
   the URL dispatchers and `LLNotifications requestAdd`; `respond` to
   notifications that open pages (`LoadWebPage`, `GotoURL`, the URL floater,
   `NE::LoadUrl`/`UrlFloater`) or to Terms of Service and MFA prompts;
   setting names outside the mapped allowlist, and any setting that holds a
   path, a program, a URL or the login; chat lines that would be viewer
   commands; everything before login except the startup, quit and `_command`
   introspection ops.
2. **At `App::send_from`, for every `NetCommand`, whatever its source.**
   - `PayResident`, `PayObject`, `BuyObject`, parcel passes, land buys and
     currency buys are **refused by default**, from the UI too, once the
     `borailis` feature is on and the bridge is enabled. *(Decision D2:
     should the UI be capped as well, or only the bridge? Ibasho caps both.)*
   - When the person enables spending in Preferences: there is a per-payment
     maximum and an **L$-per-day cap** (Second Life time day, America/Los
     Angeles, the same clock Aurora's SLT display uses). Pending payments
     count until they are answered. Land and L$ purchases stay off unless
     each one is enabled separately.
   - Outgoing local chat on channel 0 and IMs (`NC::Chat`, `NC::SendIm`, the
     friendship and teleport dialogs) count toward a daily message cap.
     The default is 3,000, under Linden Lab's 5,000/day scripted-agent
     limit.
   - Every refusal shows a local notice (an `aurora_i18n::tr!` key in en,
     fr and ja) and posts `{event: "refused", what, reason}` on
     `IbashoEvents`.
   - Counters persist in the bridge's own state file, so a restart does not
     reset them. The bridge can read the caps (`LLViewerControl get
     IbashoMax…`), and it can only **lower** them, never raise them, as
     Ibasho's daemon does.
3. **The bridge never reads or writes local files, launches programs or
   opens URLs.** Every op that could do so is refused, nothing in the
   adapter calls `open::`, `std::process` or the file APIs on behalf of an
   op, and a unit test asserts that the served op list contains none of the
   path, URL or program keys.
4. **Linden Lab grids.** Linden Lab's Scripted Agent policy requires a
   driven account to be flagged as a scripted agent. On the built-in SL
   grids (`grids.rs` knows them), the bridge answers only `_command` and quit
   until the person ticks "This account is flagged as a scripted agent" in
   the BorAIlis Preferences. The bridge cannot change that setting. Custom
   (OpenSim) grids are not gated.

## 6. MVP: the first working loop

Goal: Ibasho's daemon (unchanged, or with at most its viewer-detection
tweaked) connects through `stub.py`, sees an in-world avatar on your local
OpenSim grid, and runs `ibasho say`, `im`, `look` (without the picture),
`walk`-style `move`, `tp`, `sit`, `stand` and `touch`, plus `watch` for
events.

| Area | Included |
|---|---|
| Transport | `--leap`, the enable switch, framing, handshake, `_command` `getAPIs`, `getAPI`, `ping`, `listen`, `stoplistening` |
| Events | `LLChat` → `chat`; `IbashoEvents`: `im`, `move_done`, `refused`; `StartupState` (enough for the daemon's login detection); `LLTeleport` |
| IM / chat | `IbashoIM send` (person to person first, then groups), `LLChatBar sendChat` (bypassing chat commands) |
| Awareness | `IbashoAgent people`; `IbashoObjects nearby` and `get` with the property throttle and cache; `LLAgent getPosition`, `getID` |
| Motion | `IbashoAgent move`/`stop`; `LLAgent requestTeleport`; `requestSit`, `requestStand`, `requestTouch` |
| Settings | `LLViewerControl get` for `CurrentGrid` and the `Ibasho*` caps only (enough for the daemon's start-up), and `set` limited to lowering caps |
| Policy | the served-op allowlist, the pre-login gate, the message cap, pay/buy refused, the Linden Lab grid gate |
| Not in the MVP | notifications forwarding, build ops, money ops (beyond refusing them), inventory and appearance, spectator, idle FPS, branding, the `/rpc` script editor |

**Daemon compatibility check.** At connect time `daemon.py` calls
`getAPIs`, checks for `IbashoAgent`, lists the ops of the four Ibasho APIs,
sets the `Ibasho*` caps, forwards notifications (`LLNotifications forward`),
listens to `StartupState`, `LLChat`, `LLTeleport` and `LLAutopilot`, and
asks `postStartupState`. The MVP must therefore also answer
`LLNotifications forward` (accept it, emitting nothing yet) and `getAPI` for
all four Ibasho pumps, even those whose ops are not served yet. Unserved ops
answer `{error: "not implemented in BorAIlis yet"}`. Otherwise the daemon
falls back to treating the viewer as stock.

### Planned commits for the MVP (small, each one green under `check.ps1`)

1. Docs: this plan, and `docs/borailis-hooks.md` (empty table).
2. `borailis-bridge` crate skeleton, the workspace member and feature hooks.
3. LEAP framing and handshake, with unit tests (random-bytes test included).
4. `_command` pump and the pump/op registry with `getAPIs`/`getAPI`.
5. Op argument parsing for the MVP ops, with unit tests.
6. Policy: the allowlist, pre-login gate, message counter and money refusal,
   with unit tests.
7. Viewer adapter: `--leap`, the enable switch, child process, frame drain.
8. Events: chat, im, teleport, StartupState.
9. Ops: sendChat, IM send, people, getPosition/getID.
10. Ops: objects nearby/get with the property throttle and cache.
11. Ops: teleport, sit, stand, touch.
12. Ops: move/stop and `move_done`.
13. Demo scenario `AURORA_DEMO_AGENT_BRIDGE` and a fake-client test harness.

## 7. Later phases (requirements you gave)

- **Spectator mode.** A guard at the top of `App::window_event` drops
  keyboard, mouse, wheel, IME, touch and file-drop events while spectating.
  It keeps resize, close, focus, scale-factor and redraw events.
  `device_event` mouse motion is dropped too. Mouselook does not grab or
  hide the real cursor (`set_mouselook_grab`, `cursor_hold.rs`). Bridge ops
  still work because they never go through winit. It can be toggled from
  `IbashoAgent spectator {on}` and from Preferences/Advanced. Like Ibasho,
  it is on at every launch while the bridge is enabled and is not saved
  (decision D3). Size: M.
- **Idle FPS.** `idle.rs` tracks the last request time. When no request has
  arrived for `idle_after` seconds (default 5) while in world, not
  teleporting and not on autopilot, the cap becomes `idle_fps` (default 0 =
  off). It is folded into the `frame_cap` result at its call site, and the
  first request after a quiet spell lifts it on the next frame. Size: S.
- **Notifications** (`notify`, `respond`, `cancel`) with Linden Lab names
  and the "answerable vs dismiss-only" split from Ibasho's policy. Size: M.
- **Build ops, money ops, inventory, appearance, `findPlaces`, `profile`
  and the rest of §2.** Size: L in total, done in the order the tooling uses
  them.
- **`streamUI`, `hideAvatars`, `renderUI`.** Size: M–L.
- **Branding (§8).** Size: M.

## 8. Branding (a later phase, planned here so it stays in one place)

- `crates/aurora-viewer/src/branding/` (feature-gated) holds the product
  name `BorAIlis`, the window-title format, the icon bytes (a placeholder
  icon, not the wolf: `assets/borailis/` with its own licence line), the
  About lines, and the app-data folder names.
- The window title, the About window, the taskbar icon (`aurora.ico`/`.icns`,
  `packaging/linux/*.desktop`) and the macOS `Info.plist` names call
  `branding::` instead of literals. Each call site is one `// BORAILIS:`
  hook.
- About keeps every Aurora copyright and licence notice and
  `THIRD-PARTY-LICENSES.md`. It adds: "BorAIlis is a modified version of
  Aurora Viewer, changed from <date> on; it is not made or endorsed by the
  Aurora Viewer team." (TRADEMARKS.md "Modified versions", GPLv3 §5(a).)
- **Separate data folders.** BorAIlis keeps its settings, cache, logs and
  keyring entries apart from Aurora's (Aurora uses
  `ProjectDirs::from("org", "Aurora", "AuroraViewer")` and the keyring
  services in `credentials.rs`), so the two can run side by side without
  sharing settings or saved logins. *(Decision D4: separate, which is my
  recommendation, or shared with Aurora.)*
- User-visible strings that say "Aurora Viewer" through `tr!` get BorAIlis
  overrides in a fork-owned Fluent file loaded after the catalogues, rather
  than edits to `aurora-i18n/locales/*.ftl` (fewer conflicts).

## 9. Testing

- **Unit tests** (in the new crate, `src/<module>/tests.rs` files, as Aurora
  lays them out; run with `cargo test --workspace borailis`): framing
  (split, oversize, garbage, partial reads), handshake shape, every MVP op's
  argument parsing (missing, wrong type, out of range, extra keys), event
  LLSD shapes against fixtures taken from Ibasho's docs, policy (allowlist,
  pre-login, the Linden Lab grid gate, message cap at the SLT day boundary,
  per-payment and per-day L$ caps with pending payments, refused files and
  URLs), the idle and spectator state machines.
- **Fake client.** A small test-only Rust client in the crate that speaks
  `leap.py`'s side (notation out, binary in) and drives the adapter in demo
  mode, plus a run of Ibasho's own `tests/` fake-viewer expectations where
  they apply.
- **Demo scenario** `AURORA_DEMO_AGENT_BRIDGE`: the demo plaza driven by a
  scripted client (say, IM, walk, sit, touch), with captures. This is
  documented in a fork-owned `docs/borailis-testing.md` rather than
  `docs/TESTING.md`, to avoid another hook.
- **Your OpenSim grid first.** You log in, then `ibasho up` drives it. I
  give you a step-by-step checklist per op. Second Life only after that,
  done by you, on an account flagged as a scripted agent.
- `check.ps1` stays green at every commit. The `borailis` feature is in
  `default`, so it is always built and linted.

## 10. Decisions I need from you

- **D1. Uploads and snapshots.** Your rule ("nothing on the bridge reads or
  writes local files") means `upload`, `uploadMesh` and `saveSnapshot` are
  refused. Ibasho's `ibasho look` and `shot` use snapshots. Should I (a)
  keep them refused, or (b) add in-band variants later, where image bytes
  come over LEAP and a snapshot returns PNG bytes in the reply, with no
  paths? (b) needs a small change on the Ibasho side.
- **D2. Do the money caps hold for the UI as well**, as in Ibasho, or only
  for the bridge?
- **D3. Spectator at launch**: on at every launch while the bridge is
  enabled (as Ibasho does), or remembered?
- **D4. Data folders and keyring**: separate from Aurora's (recommended) or
  shared?
- **D5. Ibasho daemon detection.** The daemon decides "Ibasho viewer or
  stock" from `getAPIs`. If BorAIlis exposes the four `Ibasho*` pump names
  exactly, no daemon change is needed. Should we reuse those names, or use
  `Borailis*` aliases plus a one-line daemon change?
