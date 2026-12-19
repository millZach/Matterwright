"""Installed in the two tool folders. Observe calls at the host boundary."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import uuid

# A trial does not offer these. A raw request or a server passes by this log, and review is
# for people. The sitter's instructions say so. Saying it again at the call keeps the trial.
WITHHELD = ("request", "serve", "review", "pins", "review-server")
# Raise when a change here alters what a sitter can do or what a record means.
VERSION = 2


def peak(child=None):
    if sys.platform == "win32":
        import ctypes as c

        # PROCESS_MEMORY_COUNTERS starts with two DWORDs and eight SIZE_Ts.
        class Counters(c.Structure):
            _fields_ = [("size", c.c_uint32), ("faults", c.c_uint32),
                        ("peak", c.c_size_t), ("rest", c.c_size_t * 7)]

        counters = Counters()
        handle = c.c_void_p(child._handle if child else -1)
        if c.windll.psapi.GetProcessMemoryInfo(handle, c.byref(counters), c.sizeof(counters)):
            return counters.peak
    elif sys.platform.startswith("linux"):
        import resource
        who = resource.RUSAGE_CHILDREN if child else resource.RUSAGE_SELF
        return resource.getrusage(who).ru_maxrss * 1024
    return None


def record(action, start, ok, memory, sheet=None, withheld=False):
    root = Path(os.environ["MW_TRIAL_WORK"]).resolve()
    log = root / ".mw-events"
    log.mkdir(exist_ok=True)
    key = f"{time.time_ns()}-{uuid.uuid4().hex}"
    data = dict(action=action, seconds=time.perf_counter() - start, ok=ok, peak_bytes=memory,
                wrapper=VERSION)
    if withheld:
        data["withheld"] = True
    if sheet and ok:
        path = Path(sheet).resolve()
        data["path"] = str(path)
        if path.is_relative_to(root) and path.is_file():
            data["copy"] = key + ".png"
            shutil.copyfile(path, log / data["copy"])
    (log / (key + ".json")).write_text(json.dumps(data), encoding="utf8")


def withhold(action):
    """Record a call that a trial does not offer. Return the words for the sitter."""
    record(action, time.perf_counter(), False, None, withheld=True)
    return f"{action} is not available in a trial."


def instrument():
    from matterwright import _engine, _model

    request = _engine.request

    def measured(engine, action, **fields):
        if action in WITHHELD:
            raise RuntimeError(withhold(action))
        start, ok = time.perf_counter(), False
        try:
            result = request(engine, action, **fields)
            ok = True
            return result
        finally:
            record(action, start, ok, peak(), fields.get("path") if action == "sheet" else None)

    _engine.request = _model.request = measured


def commands(args):
    binary = Path(__file__).parent / "engine" / ("mw.exe" if os.name == "nt" else "mw")
    action = args[0] if args else ""
    if action in WITHHELD:
        print("mw " + withhold(action), "Use the named commands, such as mw run <file>.",
              file=sys.stderr)
        return 2
    path = None
    if action == "sheet":
        # The native CLI takes two arguments. Observe the same path it receives.
        args = [word for arg in args for word in (arg.split("=", 1) if arg.startswith("--to=") else [arg])]
        for flag, value in zip(args, args[1:]):
            if flag == "--to":
                path = value
    start = time.perf_counter()
    with subprocess.Popen([binary, *args]) as child:
        code = child.wait()
        record(action, start, code == 0, peak(child), path)
    return code


if __name__ == "__main__":
    sys.exit(commands(sys.argv[1:]))
elif __name__ == "mw_trial_observe" and "MW_TRIAL_WORK" in os.environ:
    # Only the copy that a tool folder's path file loads. The runner imports this file too.
    instrument()
