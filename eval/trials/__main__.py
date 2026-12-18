"""Prepare hosts, run one trial or a paired set, or summarize saved trials."""

import argparse
from pathlib import Path
import socket
import subprocess
import sys

from . import hosts, runner


def positive(value):
    n = int(value)
    if n <= 0:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return n


def outside_repo(out):
    # Words in a command end at white space, so an allowed place may not contain any.
    if any(char.isspace() for char in str(out)):
        raise ValueError("--out must not contain white space")
    for folder in (out, *out.parents):
        if any((folder / marker).exists() for marker in (".git", ".hg", ".svn")):
            raise ValueError("--out must be outside every repository")
    out.mkdir(parents=True, exist_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    prepare = commands.add_parser("prepare", help="build a fresh tool kit")
    run = commands.add_parser("run", help="run assignments in order, one trial at a time")
    summary = commands.add_parser("summary", help="print tables from trial.json files")
    invalidate = commands.add_parser("invalidate", help="record a breach found by review")
    clear = commands.add_parser("clear", help="withdraw a breach that review found harmless")
    clear.add_argument("--finding", required=True, help="the breach, word for word")
    for cmd in (invalidate, clear):
        cmd.add_argument("--trial", required=True, help="directory name under trials/")
        cmd.add_argument("--reason", required=True)
    for cmd in (prepare, run, summary, invalidate, clear):
        cmd.add_argument("--out", required=True, type=Path)
    run.add_argument("--task", nargs="+", type=Path, required=True, help="assignment directories")
    run.add_argument("--sitter", choices=hosts.MODELS, nargs="+", required=True)
    run.add_argument("--language", choices=[*hosts.SOURCES, "pair"], default="pair")
    run.add_argument("--condition", nargs="+", choices=runner.FEEDBACK, default=["measurements"])
    run.add_argument("--repeat", type=positive, default=1, help="first repeat number")
    run.add_argument("--repeats", type=positive, default=1)
    run.add_argument("--seed", type=int, default=1)
    run.add_argument("--seconds", type=positive, default=600, help="wall limit per phase")
    args = parser.parse_args()
    out = args.out.resolve()
    if args.action == "summary":
        from .summary import show
        return show(out)
    if args.action == "invalidate":
        path = runner.invalidate(out, args.trial, args.reason)
        print(path, "invalid")
        return 0
    if args.action == "clear":
        print(*runner.clear(out, args.trial, args.finding, args.reason))
        return 0
    outside_repo(out)
    if args.action == "prepare":
        hosts.prepare(out / "tools")
        return 0
    if not (out / "tools/kit.json").is_file():
        raise ValueError("run prepare first for this --out")
    tasks = [task.resolve() for task in args.task]
    for task in tasks:
        for name in ("brief.md", "revision.md", "checks.json"):
            runner.safe_file(task / name)
    with socket.socket() as lock:
        # A local bind, never a listener. The OS releases it even after a crash.
        try:
            lock.bind(("127.0.0.1", 48237))
        except OSError as exc:
            raise ValueError("trial lock unavailable (is another trial running?)") from exc
        failed = False
        for task, spec in runner.schedule(tasks, args.sitter, args.condition, args.language,
                                          args.repeat, args.repeats, args.seed):
            path, trial = runner.run_trial(out, task, spec, args.seconds)
            print(path, trial["status"], *trial["breaches"],
                  *(error["message"] for error in trial["errors"]), flush=True)
            failed |= trial["status"] == "invalid"
        return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
