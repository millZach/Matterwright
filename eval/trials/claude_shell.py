"""Run one shell command inside the configured sandbox with a clean environment."""

import base64
import json
import os
import subprocess
import sys


def main():
    if len(sys.argv) != 3:
        return 2
    with open(sys.argv[1], encoding="utf8") as stream:
        config = json.load(stream)
    script = base64.b64decode(sys.argv[2].encode("ascii"), validate=True).decode("utf8")
    if os.name == "nt":
        inner = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script]
    else:
        inner = ["/bin/sh", "-c", script]
    try:
        return subprocess.run([*config["sandbox"], *inner], env=config["env"],
                              stdin=subprocess.DEVNULL).returncode
    except OSError as error:
        # Most often a command longer than the system allows on one command line.
        print(f"this command could not be started ({len(script)} characters): {error.strerror}. "
              "Put a long script in a file and run the file.", file=sys.stderr)
        return 126


if __name__ == "__main__":
    sys.exit(main())
