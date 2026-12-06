# Testing BorAIlis's agent bridge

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
`~/Ibasho/data/shots` by default. A Preferences page for them is a later phase.

`BORAILIS_HOME=<folder>` puts every bridge file under that folder instead
(`config/agent-bridge.json`, `data/agent-bridge-state.json`, `data/agent/`),
so a test never touches the person's own settings.

## The probe, in demo mode

`crates/borailis-bridge/examples/leap_probe.rs` is a LEAP child that walks
through the MVP ops as Ibasho's daemon would, then quits the viewer:

```bash
cargo build --example leap_probe -p borailis-bridge
mkdir -p .scratch/bridge/home/config && echo '{"enabled": true}' > .scratch/bridge/home/config/agent-bridge.json
BORAILIS_HOME=$PWD/.scratch/bridge/home BORAILIS_PROBE_OUT=$PWD/.scratch/bridge/transcript.txt AURORA_DEMO=1 \
  cargo run -p aurora-viewer -- --title "Test agent-bridge [AUTOMATION - DO NOT TOUCH]" --leap "$PWD/target/debug/examples/leap_probe"
```

Its summary lines (`probe: …`) are in the viewer's log; every request,
answer and event is in the transcript. `BORAILIS_PROBE_STAY=1` keeps the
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
Ibasho's pictures folder. Not usable yet with BorAIlis: `ibasho up`, `login`
and `selfcheck` (they need the Second Life viewer's saved-login file and
auto-login, and the build ops); notifications (answering
dialogs, offers, teleport requests); money, build and inventory ops.

What the grid shows that the demo can't: object names and owners in
`look`, incoming IMs, teleports between regions (`ibasho tp`), and how the
agent's chat and IMs appear to other residents.
