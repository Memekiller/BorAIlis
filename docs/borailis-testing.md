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
`allow_land_buy`, `spectator`. A Preferences page for them is a later phase.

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

## With Ibasho's tooling on a grid

Point Ibasho's launcher at the BorAIlis executable; its `--leap` command
(the stub) is unchanged. Test on a local OpenSim grid first; Second Life
only with an account flagged as a scripted agent and
`scripted_agent_confirmed` set.
