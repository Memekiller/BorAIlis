#!/usr/bin/env bash
# BorAIlis only: start BorAIlis with Ibasho's stub as its --leap child, for the
# Ibasho daemon of IBASHO_HOME (docs/borailis-testing.md, "On a grid").
#
# The person runs it, then logs in in the BorAIlis window themselves. It
# changes no setting: the agent bridge must already be enabled (and, on
# Second Life, the account confirmed as a scripted agent) in BorAIlis's
# agent-bridge.json, and the Ibasho daemon must be running (`ibasho daemon`).
#
#   IBASHO_PYTHON  the Python that has Ibasho installed (default: python3)
#   IBASHO_HOME    Ibasho's folder (default: ~/Ibasho), as for `ibasho`
#   BORAILIS_EXE   the viewer (default: this checkout's target/debug/aurora-viewer)
# Extra arguments go to the viewer (e.g. --title "Grid test").
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
py=$(command -v "${IBASHO_PYTHON:-python3}") || { echo "no Python at ${IBASHO_PYTHON:-python3}" >&2; exit 1; }
viewer=${BORAILIS_EXE:-$repo/target/debug/aurora-viewer}
[ -x "$viewer" ] || { echo "no viewer at $viewer (cargo build -p aurora-viewer)" >&2; exit 1; }

# the daemon's LEAP port, the stub's proof (derived from the install token, as
# `ibasho up` does), the stub's log, and where the stub is
read -r port proof stub_log stub < <("$py" -I -c '
from pathlib import Path
import ibasho
from ibasho import config
c = config.load()
token = (c.state_dir / "token").read_text().strip()
print(c.leap_port, config.leap_token(token), c.state_dir / "stub.log", Path(ibasho.__file__).with_name("stub.py"))
') || { echo "Ibasho's config or token not found: run \`ibasho daemon\` once first" >&2; exit 1; }

case "$py$stub" in
  *" "*) echo "the --leap command can't hold spaces: $py $stub" >&2; exit 1 ;;
esac

# BorAIlis's own settings: read, never written here
settings=$("$py" -I -c '
import os, sys
from pathlib import Path
home = os.environ.get("BORAILIS_HOME")
if home:
    print(Path(home) / "config" / "agent-bridge.json")
elif sys.platform == "win32":
    print(Path(os.environ["APPDATA"]) / "BorAIlis" / "BorAIlis" / "config" / "agent-bridge.json")
elif sys.platform == "darwin":
    print(Path.home() / "Library" / "Application Support" / "org.BorAIlis.BorAIlis" / "agent-bridge.json")
else:
    print(Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "borailis" / "agent-bridge.json")
')
if ! grep -q '"enabled": *true' "$settings" 2>/dev/null; then
  echo "the agent bridge is off: put {\"enabled\": true} in $settings (and \"scripted_agent_confirmed\": true" >&2
  echo "once the account is flagged as a scripted agent, for Second Life)" >&2
  exit 1
fi

echo "BorAIlis: $viewer"
echo "LEAP child: $py $stub -> daemon port $port (stub log $stub_log)"
echo "Log in in the window; the daemon sees the avatar once it is in world (ibasho status)."
IBASHO_LEAP_PORT=$port IBASHO_LEAP_TOKEN=$proof IBASHO_STUB_LOG=$stub_log \
  exec "$viewer" --leap "$py $stub" "$@"
