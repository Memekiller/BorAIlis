# Testing BorAIlis's agent bridge

To set BorAIlis up and use it, see [borailis-setup.md](borailis-setup.md).

## Settings

The bridge starts only when the viewer gets `--leap CMD` **and** the
bridge is enabled in BorAIlis's own settings file, `agent-bridge.json` in
BorAIlis's configuration folder (`~/.config/borailis/` on Linux,
`%APPDATA%\BorAIlis\BorAIlis\config\` on Windows):

```json
{ "enabled": true }
```

Other keys (all optional): `scripted_agent_confirmed` (needed on Linden Lab
grids), `max_messages_per_day` (3000), `allow_currency_buy`,
`allow_land_buy`, `spectator`, and `shots_dirs`: the folders the agent's
pictures may be written to (the sandbox; default BorAIlis's own
`agent/shots`). For Ibasho, name its pictures folder there,
`~/Ibasho/data/shots` by default. `upload_dirs`: the folders the agent's
uploads may be read from (default BorAIlis's own `agent/uploads`). For
Ibasho, name the folder its daemon copies them to,
`~/Ibasho/data/state/uploads` by default. A Preferences page for them is a
later phase.

`spectator: true` starts with the person's mouse and keyboard kept out of
the window; **Ctrl+Alt+Shift+S** gives them back. `IbashoAgent spectator`
switches it for the run, never in the file. Closing, moving and resizing the
window always work.

`BORAILIS_HOME=<folder>` puts every bridge file under that folder instead
(`config/agent-bridge.json`, `data/agent-bridge-state.json`, `data/agent/`),
so a test never touches the person's own settings.

## The control panel

Me › Agent control panel, or its button at the top right of the login
screen: no `--leap`, no terminal. Start runs Ibasho's daemon and links the
viewer to it; the person logs the avatar in; the agent wakes once that
avatar (the config's `agent.name`, no other) is in world. Stop is `ibasho
keeper stop`: the agent wraps up, the avatar logs out, the viewer closes.
With **The avatar is a Nanite Systems robot** on (`nanite_systems`, off by
default), the sidecar of [contrib/nanite-systems](../contrib/nanite-systems/README.md)
runs with it, unless one was started by hand.

The panel reads Ibasho's folder: `ibasho_home` in `agent-bridge.json`,
`~/Ibasho` by default, with its Python in `venv/`. Another agent is another
folder. It writes there only through Ibasho's commands, and the five
`[keeper]` settings it shows, once Ibasho has accepted them. The code is
`crates/borailis-bridge/src/control/` (Ibasho's side) and
`app/borailis/{control,panel}.rs` (the viewer's). Nothing in it can be
reached by an op: the agent can't start programs or raise its limits.

### The control window that stays

Ibasho's keeper outlives the viewer: the agent naps, or opens the viewer
again. A hidden process started with the viewer (`--agent-controls`) notices
when it is gone, closed or crashed, and shows a small window with the agent's
state and its stop buttons if the keeper still runs. It goes when a viewer
opens, or once the agent is off. Closing it stops nothing.

`AURORA_DEMO_BORAILIS_POPOUT=<file.png>[,stop|,stop-now]` (with
`BORAILIS_HOME`) takes a picture of it, then presses the button.

### The agent's own login

`auto_login` in `agent-bridge.json` ("may open this viewer and log in by
itself" in the panel, off by default) lets `ibasho up` work: turning it on
names this BorAIlis in Ibasho's `viewer.path`, and leaves a note where Ibasho
looks for a saved login. Outside Windows, Ibasho starts only a program in a
folder named `bin`, as in the Linux package; on macOS it can't start the app
yet. The window Ibasho opens (`--autologin`) logs in the config's
`agent.name` on its grid, no other account, and only with a password the
person had BorAIlis remember. It tries once per window, and not while another
BorAIlis is open. When the grid wants the person (password, code, terms),
`login_held` stops every later try until they have logged that avatar in by
hand. `ibasho up` gets the reason from the viewer's output.

In demo mode, `AURORA_DEMO_BORAILIS_PANEL=<step>[,<step>…]` opens it and
presses its buttons in turn: `start`, `note`, `save` (a $3.30 daily limit),
`login` (the agent's own login), `refused` (a login refused for want of a
code), `stop`, `stop-now`, `bottom` to scroll to its end, or `open` for the window alone. Use a scratch Ibasho
folder (`agent.name = "Aurora Demo"`, a non-Linden grid with a
`login_uri`, its own ports) and a `keeper.claude` that stands in for Claude
Code: the real one costs money.

## A build to share

`scripts/borailis-package.sh` (Linux, everything committed) makes a release
build without this PC's paths and user name, and stops if one is left. It
writes the viewer and its source to `.scratch/dist/`: give both, the GPL
asks for the source.

## The probe, in demo mode

`crates/borailis-bridge/examples/leap_probe.rs` is a LEAP child that walks
through the MVP ops as Ibasho's daemon would, then quits the viewer:

`BORAILIS_PROBE_CASE` adds one short check: `stuck` (with
`AURORA_DEMO_AVATAR_TRAVEL=stuck-stop`: a walk that is held still steps back
twice, "the walk is stuck" in the log, then ends) or `overhead` (a roof over
the avatar, pictured from straight above, where it is cut away, then from the
side, where it stays: `BORAILIS_PROBE_SHOT` and the same name with `-slant`).
`AURORA_DEMO_BORAILIS_PANEL=mind` or `journal` opens the window on the
agent's thoughts.

```bash
cargo build --example leap_probe -p borailis-bridge
mkdir -p .scratch/bridge/home/config && echo '{"enabled": true}' > .scratch/bridge/home/config/agent-bridge.json
BORAILIS_HOME=$PWD/.scratch/bridge/home BORAILIS_PROBE_OUT=$PWD/.scratch/bridge/transcript.txt AURORA_DEMO=1 \
  cargo run -p aurora-viewer -- --title "Test agent-bridge [AUTOMATION - DO NOT TOUCH]" --leap "$PWD/target/debug/examples/leap_probe"
```

Its summary lines (`probe: …`) are in the viewer's log; every request,
answer and event is in the transcript. `BORAILIS_PROBE_OPS=1` adds
the later ops (money, building, spectator, uploads; `BORAILIS_PROBE_UPLOAD=<file
in the uploads folder>` is quoted, never sent; a walk round a
wall it builds; with `BORAILIS_PROBE_SHOT=<picture in the shots folder>`, a click), `BORAILIS_PROBE_STAY=1` keeps the
viewer open at the end. The demo answers no object-property request, so
`nearby` comes back with `timed_out` and no names there.

## With Ibasho's daemon, in demo mode

Ibasho's own daemon and `ibasho` commands, unchanged, drive BorAIlis
through Ibasho's stub. In a scratch folder:

1. A Python 3.12+ virtual environment with Ibasho installed
   (`pip install -e ../ibasho`).
2. A config made from `ibasho.config.TEMPLATE` with `IBASHO_HOME` pointing
   at the scratch folder: any non-Linden grid name, ports other than the
   defaults if another Ibasho runs, and `[viewer] user_dir` set to a
   scratch folder (by default it is the Second Life viewer's own).
3. `ibasho daemon` (foreground) with that `IBASHO_HOME`.
4. The viewer, with the stub's environment (`IBASHO_LEAP_PORT`, and
   `IBASHO_LEAP_TOKEN` = `ibasho.config.leap_token(<the daemon's token>)`),
   `BORAILIS_HOME` holding `{"enabled": true}`, `AURORA_DEMO=1`, and
   `--leap "<venv python> <ibasho>/src/ibasho/stub.py"`.

Checked this way (2026-12-01): `status` (the daemon reports an Ibasho
viewer, the avatar's id and name), `look` (people, objects nearest first;
the picture is refused until the sandbox phase), `say`, `touch`, `sit`,
`stand`, `walk` (autopilot, going round people), `friends`, `ims`, `im` to
a person and to a group, and the events they bring (`chat`, `im` out,
`refused`).

## On a grid (Second Life)

The person does every step that touches the account or the grid; the
agents working on this repository never log in (AGENTS.md, rule 1).

Once, before the first test:

1. **A test account**, an alt rather than a main account, **flagged as a
   scripted agent** at https://secondlife.com/my/account/sisa.php (Linden
   Lab's Scripted Agent Policy for any account a program drives).
2. **Ibasho installed** in a Python 3.12+ environment (`pip install -e
   ../ibasho`) and **configured** with `ibasho init`: `grid.name =
   "secondlife"`, `grid.scripted_agent_flag_confirmed = true`. Its `[caps]`
   still hold on the daemon's side; BorAIlis has no money caps of its own.
3. **BorAIlis's bridge settings**, `~/.config/borailis/agent-bridge.json` on
   Linux (`%APPDATA%\BorAIlis\BorAIlis\config\` on Windows):

   ```json
   { "enabled": true, "scripted_agent_confirmed": true }
   ```

   Without `scripted_agent_confirmed`, the bridge refuses everything but
   quitting on Linden Lab's grids, whatever Ibasho's config says.

Each test:

```bash
ibasho daemon                                 # in its own terminal
IBASHO_PYTHON=/path/to/venv/bin/python scripts/borailis-agent.sh --title "Grid test"
```

`scripts/borailis-agent.sh` starts BorAIlis with Ibasho's stub as its
`--leap` child; it reads the settings and changes none. Choose Second Life
on the login screen and log in by hand: BorAIlis keeps its own saved
logins, apart from Aurora's, so the first time it has none. Once in world,
`ibasho status` names the avatar, and the `ibasho` commands drive it:
`look`, `say`, `im`, `walk`, `sit`, `stand`, `touch`, `friends`, `ims`.

Pictures (`ibasho shot`, the one in `look`) work once `shots_dirs` names
Ibasho's pictures folder, and uploads once `upload_dirs` names its uploads
folder. `IbashoAgent clickAt` (click a spot of the last picture) is BorAIlis's
own op: the daemon passes it only with `allow = ["IbashoAgent clickAt"]`
under `[policy]` in the person's `config.toml`. The same goes for three more:

- `IbashoAgent menu {find?}` lists the main menu's entries an agent may use,
  `menuRun {id}` uses one. They are allowed one by one in `ops/menu.rs`; none
  reaches a file, a web page, money, settings or the control panel.
- `IbashoAgent weather {on?, fall?, amount?, wind?, fog?, thunder?,
  northern_lights?}` sets the Aurora Weather window's settings (drawn by this
  viewer only, and kept until changed); without arguments, it reads them.

Not served: `textureStats`, `streamUI`, `hideAvatars`, `getHidden`, and what
the bridge never serves (windows, keys, links). `ibasho up` works once the
agent may log in by itself (above); `ibasho login` is for Ibasho's own viewer.

First things to try for the ops that only a grid answers, cheapest first:
`balance`; `create` then `modify`, `link`, `unlink`, `take` and `rez` of a box
on land where building is allowed; an upload with `quote` before a real one;
L$1 paid to an account of the person's own.

What the grid shows that the demo can't: object names and owners in
`look`, incoming IMs, teleports between regions (`ibasho tp`), and how the
agent's chat and IMs appear to other residents.
