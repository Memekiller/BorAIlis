"""Tests of the Nanite Systems sidecar's rules: `python -I -m unittest test_ns_sidecar` from this folder."""

import json
import tempfile
import unittest
from pathlib import Path

from ns_sidecar import OWNER_SAY, Sidecar

ME = "a0e0a6e1-0000-0000-0000-000000000001"
CONTROLLER = "c0c00000-0000-0000-0000-000000000001"
STRANGER_OBJ = "50500000-0000-0000-0000-000000000001"


def owner_say(msg):
    return {"message": msg, "chat_type": OWNER_SAY, "source": 2, "from_id": CONTROLLER}


def object_says(msg, obj):
    return {"message": msg, "chat_type": 1, "source": 2, "from_id": obj}


class SidecarTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.life = Path(self.tmp.name)
        (self.life / "personas").mkdir()
        (self.life / "personas" / "bubbly.md").write_text("You are Sky, bubbly.")
        self.side = Sidecar(self.life, ME)
        self.side.worn = {CONTROLLER}

    def tearDown(self):
        self.tmp.cleanup()

    def test_a_worn_controller_switches_the_persona_and_wakes_the_agent(self):
        notes = self.side.handle(object_says("activating persona: Bubbly", CONTROLLER))
        self.assertEqual(len(notes), 1)
        self.assertTrue(notes[0].wake)
        self.assertEqual(notes[0].data["persona"], "bubbly")
        text = (self.life / "persona.md").read_text()
        self.assertIn("You are Sky, bubbly.", text)
        # the same persona again: noted, no wake
        again = self.side.handle(owner_say("[persona] activated bubbly"))
        self.assertFalse(again[0].wake)

    def test_a_strangers_object_changes_nothing(self):
        self.assertEqual(self.side.handle(object_says("activating persona: bubbly", STRANGER_OBJ)), [])
        self.assertEqual(self.side.handle(object_says("battery: critical (2%)", STRANGER_OBJ)), [])
        self.assertFalse((self.life / "persona.md").exists())
        # a resident typing it in chat neither
        self.assertEqual(self.side.handle({"message": "activating persona: bubbly", "chat_type": 1, "source": 1,
                                           "from_id": "someone"}), [])

    def test_status_lines_only_count_as_owner_say_even_from_worn_objects(self):
        self.assertEqual(self.side.handle(object_says("battery: low (10%)", CONTROLLER)), [])

    def test_an_unknown_persona_is_reported_not_applied(self):
        notes = self.side.handle(owner_say("activating persona: nosuch"))
        self.assertTrue(notes[0].wake)
        self.assertIn("personas/nosuch.md doesn't exist", notes[0].text)
        self.assertFalse((self.life / "persona.md").exists())
        # a name that is a path never even matches
        self.assertEqual(self.side.handle(owner_say("activating persona: ../../etc")), [])

    def test_battery_lines_keep_body_md_and_wake_only_when_low(self):
        low = self.side.handle(owner_say("battery: low (18%)"), now=1000)
        self.assertTrue(low[0].wake)
        self.assertEqual(low[0].data, {"battery": 18, "state": "low"})
        body = (self.life / "body.md").read_text()
        self.assertIn("Battery: 18% - low", body)
        charging = self.side.handle(owner_say("battery: charging (19%)"), now=1001)
        self.assertFalse(charging[0].wake)
        self.assertIn("19% (charging)", (self.life / "body.md").read_text())
        self.assertTrue(self.side.handle(owner_say("battery: critical (4%)"))[0].wake)
        self.assertFalse(self.side.handle(owner_say("battery: level (55%)"))[0].wake)

    def test_health_lines(self):
        notes = self.side.handle(owner_say("health: damaged (60%)"))
        self.assertTrue(notes[0].wake)
        self.assertIn("Health: 60% - damaged", (self.life / "body.md").read_text())
        self.assertFalse(self.side.handle(owner_say("health: repaired (100%)"))[0].wake)

    def test_the_raw_status_dump_is_kept(self):
        notes = self.side.handle(owner_say('ares status: {"charge-ratio": 0.5, "charging": 0}'))
        self.assertFalse(notes[0].wake)
        self.assertEqual(json.loads((self.life / "body-status.json").read_text())["charge-ratio"], 0.5)

    def test_other_lines_are_ignored(self):
        self.assertEqual(self.side.handle(owner_say("Hello, Avatar.")), [])
        self.assertEqual(self.side.handle(owner_say("battery: low (abc%)")), [])


if __name__ == "__main__":
    unittest.main()
