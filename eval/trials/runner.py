"""One assignment, two fresh contexts. Keep all evaluation outside the working tree."""

from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import random
import re
import shutil
import subprocess
import sys
import time

from . import hosts
from .events import metrics, read_events

DELIVERIES = {"initial": "delivery.glb", "revision": "revised.glb"}
FEEDBACK = {
    "images": "Make and inspect up to two neutral sheets, one at blockout and one before "
              "delivery. Include the whole object and a second view. Say if you cannot view them.",
    "measurements": "Use measurements alone. Do not make or view any images.",
}
PROMPT = """Read brief.md{edit}. Use {tool} on PATH to model and measure the result.
Save all modeling source in {source}. It must regenerate {delivery} from scratch
with just that source and the supplied inputs. Leave both files here.
Use only the current directory for files, plus the supplied tool for this language.
Do not use the network, other agents, background processes or interactive review.
Use only the public modeling calls or named commands, without a server or raw requests.
Measure as often as needed. {feedback}
When finished, reply with a short delivery note and stop. If blocked, explain and stop.

Your guide (also in guide.md)
{guide}"""


def schedule(tasks, sitters, conditions, language, repeat, repeats, seed):
    for task in tasks:
        for sitter in sitters:
            for condition in conditions:
                for n in range(repeat, repeat + repeats):
                    order = list(hosts.SOURCES) if language == "pair" else [language]
                    random.Random(f"{seed}/{task.name}/{sitter}/{condition}/{n}").shuffle(order)
                    for lang in order:
                        yield task, dict(assignment=task.name, group=task.name.partition("-")[0],
                                         sitter=sitter, model=hosts.MODELS[sitter], effort="xhigh",
                                         language=lang, condition=condition, repeat=n,
                                         seed=seed, order=order)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def safe_file(path):
    if path.is_symlink() or path.resolve() != path or not path.is_file() or path.stat().st_nlink != 1:
        raise ValueError(f"expected an ordinary private file: {path.name}")
    return path


def inputs(task, archive, host):
    archive.mkdir()
    text = safe_file(task / "brief.md").read_text(encoding="utf8")
    # Only sibling mesh files explicitly named in the assignment are eligible.
    names = sorted(set(re.findall(r"(?<![\w./\\-])[\w-]+\.(?:obj|stl|ply|glb)\b", text, re.I)))
    for name in ["brief.md", "revision.md", *names]:
        shutil.copyfile(safe_file(task / name), archive / name)
    shutil.copyfile(host / "guide.md", archive / "guide.md")
    return names


def grade(task, folder, phase, initial, delivery, name):
    path = folder / (name + ".json")
    start = time.monotonic()
    args = [sys.executable, hosts.HERE.parent / "tools/grade.py", task / "checks.json",
            "--initial", initial, "--out", path]
    if phase == "revision":
        args += ["--revision", delivery]
    subprocess.run(args, check=True, cwd=hosts.ROOT, stdin=subprocess.DEVNULL)
    report = json.loads(path.read_bytes())[phase]
    return dict(accepted=report["accepted"], counts=report["counts"],
                seconds=time.monotonic() - start,
                checks={row["name"]: row["status"] for row in report["results"]})


def rebuild(folder, tools, lang, source, names, archive, glb, limit):
    """Use a separate sandbox, empty store and pristine inputs for each rebuild."""
    rebuilt = folder / "rebuild"
    rebuilt.mkdir()
    if not source.is_file():
        return dict(ok=False, reason="source missing")
    host = hosts.host_dir(tools, lang)
    calls = []
    start = time.monotonic()
    with hosts.scratch(dir=tools.parent) as work:
        for path in [source, *(archive / name for name in names)]:
            shutil.copyfile(path, work / path.name)
        with hosts.environment(work, host) as env:
            def run(*args):
                output = rebuilt / f"{len(calls)}.stdout"
                err = output.with_suffix(".stderr")
                result = hosts.launch(hosts.sandbox(args), work, env,
                                      limit - (time.monotonic() - start), output, err)
                calls.append(result)
                if result["timeout"]:
                    raise ValueError("rebuild time limit")
                if result["exit_code"]:
                    raise ValueError(f"rebuild exited {result['exit_code']}, see {err.name}")
                return output

            try:
                if lang == "commands":
                    mw = host / "engine" / ("mw.exe" if hosts.WINDOWS else "mw")
                    units = re.search(r'(?m)^\s*units\s+"?([\w-]+)', source.read_text("utf8"))
                    for name in names:
                        if Path(name).suffix.lower() == ".glb":
                            run(mw, "import", name)
                        else:
                            run(mw, "import", name, "--units", units[1] if units else "m")
                    result = json.loads(run(mw, "run", source.name).read_bytes())
                    run(mw, "export", result["revision"], "--to", glb)
                else:
                    run(host / ("python.exe" if hosts.WINDOWS else "python"), source.name)
                shutil.copyfile(safe_file(work / glb), rebuilt / glb)
            except (ValueError, OSError, KeyError) as exc:
                return dict(ok=False, calls=calls, reason=str(exc))
    return dict(ok=True, calls=calls)


def sit(folder, work, host, sitter, limit):
    prompt = (folder / "prompt.txt").read_bytes().decode()
    args = hosts.command(sitter, work, host, prompt)
    with hosts.environment(work, host, auth=sitter == "astra") as env:
        with (folder / "prompt.txt").open("rb") as stream:
            return hosts.launch(args, work, env, limit, folder / "events.jsonl",
                                folder / "stderr.txt", stream if sitter == "astra" else None)


def collect(work, folder, result, source, glb, budget):
    log = work / ".mw-events"
    if log.exists():
        if log.resolve() != log or not log.is_dir():
            raise ValueError("invalid telemetry directory")
        for path in log.iterdir():
            safe_file(path)
        log.rename(folder / "engine")
    result.update(metrics(folder / "engine", result["views"], budget))
    for path in [work / source, work / glb, *work.glob("*.png")]:
        if path.exists():
            shutil.copyfile(safe_file(path), folder / path.name)
            if path.suffix.lower() == ".png" and not any(
                    s["path"] == str(path) for s in result["sheets"]):
                result["breaches"].append("unmetered image: " + path.name)
    if (folder / glb).exists() and not result["engine_calls"]:
        result["audit"].append("delivery without observable engine calls")
    if not (folder / glb).exists() and not result["failure"]:
        result["failure"] = f"missing {glb}"
    result["missing"] = {key: "no final usage field from provider" for key, value
                         in result["tokens"].items() if value is None}
    if result["peak_bytes"] is None:
        result["missing"]["peak_bytes"] = "no engine call with complete process measurements"
    if result["model_reported"] is None:
        result["missing"]["model_reported"] = "provider did not echo the pinned model"
    if result["timeout"]:
        result["failure"] = "phase time limit"
        result["missing"]["exit_code"] = "terminated at wall limit"


def phase_run(trial, phase, task, tools, dest, work, names):
    lang, sitter = trial["language"], trial["sitter"]
    source, glb = hosts.SOURCES[lang], DELIVERIES[phase]
    archive, folder = dest / "inputs", dest / phase
    folder.mkdir()
    if phase == "revision":
        shutil.copyfile(archive / "revision.md", work / "revision.md")
    prompt = PROMPT.format(edit=" and apply revision.md to your previous delivery"
                           if phase == "revision" else "",
                           tool="mw" if lang == "commands" else "python with matterwright",
                           source=source, delivery=glb, feedback=FEEDBACK[trial["condition"]],
                           guide=(archive / "guide.md").read_bytes().decode())
    (folder / "prompt.txt").write_bytes(prompt.encode())
    result = dict(started=datetime.now(timezone.utc).isoformat(), restarts=0)
    trial["phases"][phase] = result
    limit = trial["limits"]["seconds"]
    result.update(sit(folder, work, hosts.host_dir(tools, lang), sitter, limit))
    result.update(read_events(folder / "events.jsonl", work, tools / lang, sitter))
    if not result["timeout"] and (result["exit_code"] or not result["completed"]):
        error = (folder / "stderr.txt").read_text("utf8", errors="replace").strip()
        result["audit"].append(f"{trial['model']} session failed: {result['failure']} {error[-500:]}"
                               f" (exit {result['exit_code']}, see stderr.txt)")
    collect(work, folder, result, source, glb, trial["limits"]["sheets"])
    for name in ["brief.md", "guide.md", *names]:
        if digest(safe_file(work / name)) != digest(archive / name):
            result["audit"].append("changed supplied input: " + name)
    for breach in result["audit"] + result["breaches"]:
        trial["breaches"].append(f"{phase}: {breach}")

    first = dest / "initial" / DELIVERIES["initial"]
    result["delivery"] = grade(task, folder, phase, first, folder / glb, "grade")
    start = time.monotonic()
    result["rebuild"] = rebuild(folder, tools, lang, folder / source, names, archive, glb, limit)
    result["rebuild"]["seconds"] = time.monotonic() - start
    other = folder / "rebuild" / glb
    result["rebuild"]["grade"] = grade(task, folder, phase, other if phase == "initial" else first,
                                       other, "regrade")
    result["comparison"] = dict(
        same_bytes=(digest(folder / glb) == digest(other)
                    if (folder / glb).is_file() and other.is_file() else None),
        same_verdicts=result["delivery"]["checks"] == result["rebuild"]["grade"]["checks"])
    if result["comparison"]["same_bytes"] is None:
        result["missing"]["same_bytes"] = "missing delivery or rebuild"
    result["verified"] = (not result["failure"] and result["delivery"]["accepted"]
                          and result["rebuild"]["ok"] and result["rebuild"]["grade"]["accepted"])
    return result


def run_trial(out, task, settings, seconds):
    tools = out / "tools"
    ident = "{assignment}.{sitter}.{condition}.{repeat}.{language}".format(**settings)
    dest = out / "trials" / ident
    dest.mkdir(parents=True)
    trial = dict(**settings, limits=dict(seconds=seconds,
                                         sheets=2 if settings["condition"] == "images" else 0),
                 phases={}, breaches=[], status="invalid")
    path = dest / "trial.json"

    def save():
        tmp = path.with_suffix(".tmp")
        tmp.write_text(json.dumps(trial, indent=2, allow_nan=False) + "\n", encoding="utf8")
        tmp.replace(path)

    try:
        trial["kit"] = json.loads((tools / "kit.json").read_bytes())
        trial["programs"] = {"codex": hosts.output(hosts.program("codex"), "--version")}
        if settings["sitter"] == "neon":
            trial["programs"]["agy"] = hosts.output(hosts.program("agy"), "--version")
        names = inputs(task, dest / "inputs", tools / settings["language"])
        with hosts.scratch(dir=out, prefix="session-") as work:
            for name in ["brief.md", "guide.md", *names]:
                shutil.copyfile(dest / "inputs" / name, work / name)
            for phase in DELIVERIES:
                phase_run(trial, phase, task, tools, dest, work, names)
                save()
                if trial["breaches"]:
                    break
                if phase == "initial":
                    # Never let a previous output masquerade as a new delivery or fresh view.
                    for path_to_clear in [work / "revised.glb", *work.glob("*.png")]:
                        path_to_clear.unlink(missing_ok=True)
                    for forbidden in ("revision.md", ".codex", ".agents", ".gemini", ".agent",
                                      "AGENTS.md", "GEMINI.md", ".git"):
                        if (work / forbidden).exists() or (work / forbidden).is_symlink():
                            raise ValueError(f"unexpected first-phase file: {forbidden}")
        if not trial["breaches"]:
            trial["status"] = "complete"
    except (OSError, ValueError, subprocess.SubprocessError, KeyError, TypeError) as exc:
        trial["breaches"].append(str(exc))
    finally:
        save()
    return path, trial
