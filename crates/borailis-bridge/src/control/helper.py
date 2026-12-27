"""BorAIlis's control panel, on Ibasho's side: run with the Python that has Ibasho installed, as
`python -I -c SOURCE COMMAND CONFIG`. Uses Ibasho's own functions, so the panel does what `ibasho` does. The last
line of stdout is the answer, as JSON; a problem is {"error": "..."}."""

import argparse
import json
import sys
from pathlib import Path


def start(ctx):
    """Ibasho's daemon, started if it isn't running, and what the viewer's link needs (as `ibasho up` passes it)."""
    import ibasho
    from ibasho.cli import lifecycle
    from ibasho.config import leap_token
    lifecycle.linden_gate(ctx.cfg)
    lifecycle.ensure_daemon(ctx)
    return {"port": ctx.cfg.leap_port, "proof": leap_token(ctx.cfg.token_file.read_text().strip()),
            "log": str(ctx.cfg.state_dir / "stub.log"), "stub": str(Path(ibasho.__file__).with_name("stub.py"))}


def stop(ctx):
    from ibasho.cli import lifecycle
    if ctx.cfg.token_file.exists():
        lifecycle.stop_daemon(ctx)
    return {}


def check(ctx):
    """The config read as the daemon and the keeper read it."""
    from ibasho.keeper import settings
    settings.load(ctx.cfg)
    return {}


def main():
    from ibasho.cli.common import Ctx, Fail
    from ibasho.config import ConfigError
    command, config = sys.argv[1:3]
    try:
        answer = {"start": start, "stop": stop, "check": check}[command](Ctx(argparse.Namespace(config=config)))
    except (Fail, ConfigError) as e:
        answer = {"error": str(e)}
    print(json.dumps(answer))


main()
