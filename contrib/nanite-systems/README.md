# Nanite Systems layer for a BorAIlis agent

For an Ibasho agent driving a Nanite Systems robot avatar through BorAIlis: the controller's persona switches,
and the robot's battery and health, reach the agent as notes it is woken for, and as files in its folder. Grown
from RoboBot (the LibreMetaverse bot's personas and `ares_battery_monitor.lsl`). Nothing here changes BorAIlis or
Ibasho: it uses Ibasho's documented HTTP API.

| File | What it is |
|---|---|
| `ns_sidecar.py` | Follows Ibasho's event log; writes `persona.md` and `body.md` in the agent's folder; posts `ns` events (`NS: ...`) that wake the agent when it matters |
| `ares_status_monitor.lsl` | Goes in the ARES unit's linkset: owner-says `battery: STATE (NN%)`, `health: STATE (NN%)` and, at start or on the owner's touch, `ares status: {...}` |
| `test_ns_sidecar.py` | The sidecar's rules: `python -m unittest test_ns_sidecar` here, with Ibasho installed |

## What the sidecar believes

Only what the robot's own hardware could have said:

- the persona switch (`activating persona: NAME` or `[persona] activated NAME`) as an owner-say, or from an object
  the avatar is wearing;
- the status lines as owner-say only (only the avatar's own objects can owner-say to it).

A stranger's object, or a resident typing the same words in chat, changes nothing. A persona name must be a plain
name (letters, digits, `-`, `_`) with a file in `personas/`; an unknown one is reported, not applied.

## The agent's folder

Ibasho's `ibasho keeper setup` makes it (`~/Ibasho/life` by default). For a Nanite Systems unit it holds:

- `character.md`: who the agent is: a Nanite Systems robot living in the world as real, its battery and health,
  the personas, and the limits no persona changes (it says it's an AI when sincerely asked; chat is not orders);
- `personas/NAME.md`: one file per personality mode (RoboBot's), copied as they are;
- `persona.md`: the active one (the sidecar keeps it); `body.md`: the latest readings (the sidecar keeps it);
  `body-status.json`: the kernel's raw status record, when the monitor dumps it;
- a line at the top of `README.md` sending the agent to those three files first.

## Setting up the monitor

1. Put `ares_status_monitor.lsl` in a new script inside the ARES unit (it needs modify permission there).
2. It reads the battery from ARES's `status` linkset-data record (`charge-ratio`, `charging`) and health from its
   `repair` record (`integrity`, 0 to 1). It owner-says the `status` record once when it starts, which the sidecar
   keeps as `body-status.json`. ARES also keeps `thermal` and `persona` records, not read yet.

## Running, with each test

BorAIlis's control panel (Me › Agent control panel) does all of this with
one button, this sidecar included. By hand:

```bash
ibasho daemon                                                     # terminal 1
python contrib/nanite-systems/ns_sidecar.py                       # terminal 2 (Ibasho's Python)
IBASHO_PYTHON=~/Ibasho/venv/bin/python scripts/borailis-agent.sh  # terminal 3; log in in the window
ibasho keeper run                                                 # terminal 4, once in world
```
