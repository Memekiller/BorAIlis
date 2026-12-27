"""Runs a sidecar (argv[1], with the rest as its arguments) that ends when our stdin closes: when the viewer that
started it ends, however it ends."""

import os
import runpy
import sys
import threading


def watch():
    while sys.stdin.buffer.read(4096):
        pass
    os._exit(0)


threading.Thread(target=watch, daemon=True).start()
sys.argv = sys.argv[1:]
runpy.run_path(sys.argv[0], run_name="__main__")
