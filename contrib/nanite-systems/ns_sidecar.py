"""Nanite Systems sidecar for an Ibasho agent driving BorAIlis.

Follows Ibasho's event log (the daemon's HTTP API) for what the robot's own hardware says in chat, and keeps the
agent's folder in step with it:

- the controller's persona switch ("activating persona: NAME", or "[persona] activated NAME"): the persona's file
  from `personas/` becomes `persona.md`, and the agent is woken to read it;
- the status monitor's lines (ares_status_monitor.lsl, owner-say): "battery: STATE (NN%)" and
  "health: STATE (NN%)" become `body.md`, and low or critical readings wake the agent;
- the monitor's raw dump, "ares status: {...}", is kept as `body-status.json` (to find the kernel's key names).

Only lines the agent's own hardware could have said are believed: an owner-say (only objects the avatar owns can
owner-say to it) or chat from an object the avatar is wearing. A stranger's object saying "activating persona: X"
in public changes nothing.

It talks to the daemon only through Ibasho's documented API (GET /events, POST /event, POST /cmd for the worn
objects), so it needs no change to Ibasho or BorAIlis. Run it beside `ibasho daemon`:

    python ns_sidecar.py [--life PATH] [--config PATH]

Ibasho is MIT-licensed; this file is part of BorAIlis (GPL-3.0-or-later).
"""

from __future__ import annotations

import argparse
import json
import logging
import re
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

log = logging.getLogger("ns_sidecar")

PERSONA = re.compile(r"(?:\[persona\]\s*activated|activating\s+persona\s*:)\s*([A-Za-z0-9_-]{1,40})", re.I)
BATTERY = re.compile(r"^\s*battery:\s*(level|ok|low|critical|charging|unplugged)\s*\((\d{1,3})%\)\s*$", re.I)
HEALTH = re.compile(r"^\s*health:\s*(level|ok|damaged|critical|repaired)\s*\((\d{1,3})%\)\s*$", re.I)
STATUS = re.compile(r"^\s*ares status:\s*(\{.*\})\s*$", re.S)

OWNER_SAY = 8          # chat_type of llOwnerSay
SOURCE_OBJECT = 2      # chat source: an object
EVENT_KIND = "ns"      # the kind of the events this posts (Ibasho: lowercase, not one of the viewer's)
WORN_REFRESH_S = 60

# what wakes the agent, and how the event reads
BATTERY_TEXT = {
    "critical": ("your battery is critical ({pct}%): find a charger and sit on it now, before you shut down", True),
    "low": ("your battery is low ({pct}%): when there's a natural pause, go and charge", True),
    "charging": ("charging started ({pct}%)", False),
    "unplugged": ("charging stopped ({pct}%)", False),
    "ok": ("battery back above the low mark ({pct}%)", False),
    "level": ("battery at {pct}%", False),
}
HEALTH_TEXT = {
    "critical": ("your health is critical ({pct}%): get to safety and find repairs", True),
    "damaged": ("you've taken damage ({pct}% health)", True),
    "repaired": ("repairs finished ({pct}% health)", False),
    "ok": ("health back to normal ({pct}%)", False),
    "level": ("health at {pct}%", False),
}


@dataclass
class Body:
    battery: int | None = None
    battery_state: str = ""
    charging: bool = False
    health: int | None = None
    health_state: str = ""
    updated: float = 0.0

    def markdown(self) -> str:
        def pct(v):
            return "unknown" if v is None else f"{v}%"
        when = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(self.updated)) if self.updated else "never"
        return (
            "# Body status\n\n"
            "Kept up to date by the Nanite Systems sidecar from your status monitor. Read it when you wake.\n\n"
            f"- Battery: {pct(self.battery)}{' (charging)' if self.charging else ''}"
            f"{f' - {self.battery_state}' if self.battery_state else ''}\n"
            f"- Health: {pct(self.health)}{f' - {self.health_state}' if self.health_state else ''}\n"
            f"- Last reading: {when}\n"
        )


@dataclass
class Notice:
    text: str
    wake: bool
    data: dict = field(default_factory=dict)


class Sidecar:
    def __init__(self, life: Path, self_id: str = ""):
        self.life = life
        self.self_id = self_id
        self.body = Body()
        self.persona = ""
        self.worn: set[str] = set()

    # ---- what to believe ----

    def trusted(self, ev: dict) -> bool:
        if ev.get("chat_type") == OWNER_SAY:
            return True
        return ev.get("source") == SOURCE_OBJECT and str(ev.get("from_id") or "") in self.worn

    # ---- one chat line ----

    def handle(self, ev: dict, now: float | None = None) -> list[Notice]:
        """What a chat event changes, as notices to post. Writes the agent's files as it goes."""
        msg = str(ev.get("message") or "")
        if not msg or not self.trusted(ev):
            return []
        now = time.time() if now is None else now
        if m := PERSONA.search(msg):
            return [self.switch_persona(m.group(1).lower())]
        if ev.get("chat_type") != OWNER_SAY:
            # status lines come from the monitor's owner-say only
            return []
        if m := BATTERY.match(msg):
            state, pct = m.group(1).lower(), min(100, int(m.group(2)))
            self.body.battery, self.body.updated = pct, now
            if state in ("charging", "unplugged"):
                self.body.charging = state == "charging"
            if state != "level":
                self.body.battery_state = state
            self.write_body()
            text, wake = BATTERY_TEXT[state]
            return [Notice(text.format(pct=pct), wake, {"battery": pct, "state": state})]
        if m := HEALTH.match(msg):
            state, pct = m.group(1).lower(), min(100, int(m.group(2)))
            self.body.health, self.body.updated = pct, now
            if state != "level":
                self.body.health_state = state
            self.write_body()
            text, wake = HEALTH_TEXT[state]
            return [Notice(text.format(pct=pct), wake, {"health": pct, "state": state})]
        if m := STATUS.match(msg):
            try:
                raw = json.loads(m.group(1))
            except ValueError:
                return []
            self.write("body-status.json", json.dumps(raw, indent=2, sort_keys=True) + "\n")
            return [Notice("your status monitor sent the kernel's raw status (body-status.json)", False)]
        return []

    def switch_persona(self, name: str) -> Notice:
        src = self.life / "personas" / f"{name}.md"
        if not src.is_file():
            return Notice(f"your controller switched to the persona '{name}', but personas/{name}.md doesn't exist: "
                          "carry on as you are, and mention it to the person", True, {"persona": name})
        if name == self.persona:
            return Notice(f"persona '{name}' re-activated", False, {"persona": name})
        self.persona = name
        self.write("persona.md", f"<!-- active persona: {name}; written by the Nanite Systems sidecar -->\n"
                                 + src.read_text(encoding="utf-8"))
        return Notice(f"your controller switched your persona to '{name}': read persona.md now, and speak and act "
                      "that way from here on", True, {"persona": name})

    # ---- files ----

    def write(self, name: str, text: str):
        path = self.life / name
        tmp = path.with_suffix(path.suffix + ".tmp")
        tmp.write_text(text, encoding="utf-8")
        tmp.replace(path)

    def write_body(self):
        self.write("body.md", self.body.markdown())


# ---- the loop ----

def worn_objects(api, self_id: str) -> set[str]:
    """The ids of what the avatar wears (BorAIlis's IbashoObjects nearby with attachments)."""
    try:
        r = api.op("IbashoObjects", "nearby", {"dist": 5, "limit": 200, "fetch": False, "attachments": True})
    except Exception as e:  # the viewer may be busy or not in world: keep the last list
        log.info("worn objects not read (%s)", e)
        return set()
    return {str(o.get("id")) for o in r.get("objects", []) if str(o.get("attached_to") or "") == self_id}


def state_path(life: Path) -> Path:
    return life / ".ns-sidecar.json"


def run(api, life: Path):
    st = api.status(fresh=True)
    self_id = str((st.get("self") or {}).get("id") or "")
    side = Sidecar(life, self_id)
    try:
        saved = json.loads(state_path(life).read_text())
        since = int(saved.get("since", 0))
        side.persona = str(saved.get("persona", ""))
    except (OSError, ValueError):
        since = int(st.get("seq", 0))   # first run: from now on, never replaying old lines
    worn_at = 0.0
    log.info("following events from %d; agent folder %s", since, life)
    while True:
        now = time.time()
        if now - worn_at > WORN_REFRESH_S:
            st = api.status(fresh=True)
            side.self_id = str((st.get("self") or {}).get("id") or side.self_id)
            if st.get("logged_in") and side.self_id:
                side.worn = worn_objects(api, side.self_id) or side.worn
            worn_at = now
        for e in api.events(since, wait=25, kinds=["chat"]):
            since = max(since, int(e.get("seq", since)))
            for n in side.handle(e.get("data") or {}):
                api.post_event(EVENT_KIND, {"text": "NS: " + n.text, "wake": n.wake, **n.data})
                log.info("%s%s", "wake: " if n.wake else "", n.text)
        state_path(life).write_text(json.dumps({"since": since, "persona": side.persona}))


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--config", help="Ibasho's config.toml (default: Ibasho's own lookup)")
    p.add_argument("--life", help="the agent's folder (default: agent.folder of the config)")
    a = p.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(message)s")
    from ibasho import config as ibasho_config
    from ibasho.api import Api, Down
    cfg = ibasho_config.load(Path(a.config) if a.config else None)
    life = Path(a.life) if a.life else cfg.agent_dir
    if not (life / "personas").is_dir():
        sys.exit(f"no personas/ folder in {life}: put the persona files there first")
    api = Api(cfg)
    while True:
        try:
            run(api, life)
        except Down as e:
            log.info("daemon not reachable (%s); trying again in 10 s", e)
            time.sleep(10)


if __name__ == "__main__":
    main()
