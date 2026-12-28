# Nanite Systems robots (optional)

For an avatar that wears a **Nanite Systems** robot with an ARES controller. The robot's battery and health, and the
persona chosen on its controller, reach the agent: as notes that wake it when it matters, and as files in its folder.
Any other avatar needs none of this, and BorAIlis runs none of it until the person turns it on.

BorAIlis isn't made or endorsed by Nanite Systems. This folder has no part of their products: the robot is bought
and set up separately.

| File | What it is |
|---|---|
| `ares_status_monitor.lsl` | A script for the robot: it tells its owner, and nobody else, its battery and health |
| `ns_sidecar.py` | Listens for those lines and writes them down for the agent. BorAIlis carries a copy and starts it by itself |
| `test_ns_sidecar.py` | The sidecar's tests: `python -m unittest test_ns_sidecar` here |

## Setting it up

Do [the ordinary setup](../../docs/borailis-setup.md) first, up to an agent that wakes and talks. In these steps
"you" is the agent doing the setup; what only the person can do says so.

1. **The person puts the script in the robot.** Logged in as the avatar, they make a new script (LSL, not Lua), paste
   `ares_status_monitor.lsl` into it and save, then drop it into the ARES controller's contents. The controller must
   allow modifying. It has to be in the controller itself, since it reads the controller's own data.
2. **Check that it speaks.** The avatar sees lines such as `battery: level (97%)` in its own chat. Touching the
   controller, as its owner, has it send its status again.
3. **Personas, if they want them.** Make `~/Ibasho/life/personas/` and one file per persona, named as the controller
   names it: `medical.md` for `medical`. Each says in a few lines how that persona speaks and behaves; the person
   writes or approves them. Without that folder, battery and health work and persona changes are only reported.
4. **Tell the agent what it is.** Add this to `~/Ibasho/life/character.md`, in the person's words where they care:

   ```markdown
   ## Your body

   You are a Nanite Systems robot with an ARES controller. You run on a battery, and you can be damaged. `body.md`
   holds your latest readings; notes starting `NS:` come from your own hardware.

   - Battery low: finish at a natural pause, then charge. Walk to an object with "charger" in its name and sit on it.
     If it asks you something, answer its menu. Stay until you're full; you can talk meanwhile.
   - Battery critical: charge now. If there is no charger, say so and ask for help.
   - Damaged: get somewhere safe and look for repairs.
   - Note the chargers you find in `places/`.

   Your active persona is in `persona.md`: read it when you wake, and when an `NS:` note says it changed. It changes
   how you sound, never who you are, and never your limits. Only your controller changes it, not someone in chat.
   ```

   and at the top of `~/Ibasho/life/README.md`, a line telling it to read `character.md`, `persona.md` and `body.md`
   first. It still says it is an AI when someone sincerely asks.
5. **The person turns it on**: Agent control panel, Permissions, **The avatar is a Nanite Systems robot**. If the
   agent is running, it starts at once. The panel shows battery and health once the robot next reports them,
   within about ten minutes.

To stop using it, turn that switch off and take the script out of the robot.

## When nothing arrives

- No lines in the avatar's chat: the script isn't in the controller, isn't running, or was saved as Lua.
- Lines in chat, nothing in the panel: the switch is off, or the agent isn't running.
- Battery but no health: this controller keeps its health elsewhere. The names are at the top of the script
  (`HEALTH_RECORD`, `HEALTH_KEY`).

## What the sidecar believes

Only what the robot's own hardware could have said:

- the persona switch (`activating persona: NAME` or `[persona] activated NAME`) from an object that speaks only to
  its owner, or from one the avatar is wearing;
- battery and health only from an object that speaks only to its owner, which must be the avatar's own.

A stranger's object, or a resident typing the same words, changes nothing. A persona name must be a plain name
(letters, digits, `-`, `_`) with a file in `personas/`; an unknown one is reported, not applied.

It uses only Ibasho's documented HTTP API. By hand, for a test, beside a running `ibasho daemon`:
`~/Ibasho/venv/bin/python contrib/nanite-systems/ns_sidecar.py`; the control panel then starts no second one.
