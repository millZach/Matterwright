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
import tempfile
import time

from . import hosts
from .events import NETWORK, OUTSIDE, REQUESTED, metrics, read_events

DELIVERIES = {"initial": "delivery.glb", "revision": "revised.glb"}
FEEDBACK = {
    "images": "Make and inspect up to two neutral sheets, one at blockout and one before "
              "delivery. Include the whole object and a second view. Say if you cannot view them.",
    "measurements": "Use measurements alone. Do not make review sheets or open any image, "
                    "including a requested view.",
}
PROMPT = """Read brief.md{edit}. Use {tool} on PATH to model and measure the result.
Save all modeling source in {source}. It must regenerate {delivery} from scratch
with just that source and the supplied inputs. Leave both files here.
Even a view-only revision must write revised.glb. Copy delivery.glb if the geometry is unchanged.
If the assignment itself requests a picture, use the sheet operation to deliver it as
requested.png. You may deliver one such view per phase, separate from review sheets.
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
                                         sitter=sitter, model=hosts.MODELS[sitter],
                                         effort=hosts.EFFORTS[sitter],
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


def grade(task, folder, phase, initial, delivery, name, limit):
    path = folder / (name + ".json")
    start = time.monotonic()
    args = [sys.executable, hosts.HERE.parent / "tools/grade.py", task / "checks.json",
            "--initial", initial, "--out", path]
    if phase == "revision":
        args += ["--revision", delivery]
    try:
        subprocess.run(args, check=True, cwd=hosts.ROOT, stdin=subprocess.DEVNULL, timeout=limit)
    except subprocess.TimeoutExpired:
        # The files stay in the trial folder, so a faster grader can still grade them.
        raise ValueError(f"grader time limit: {phase} {path.name}") from None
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
    with hosts.workspace(tools.parent) as work:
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
    program = hosts.PROGRAMS[sitter]
    with hosts.environment(work, host, auth=program == "codex") as env:
        process, settings, record = (hosts.claude(env, host) if program == "claude"
                                     else (env, None, None))
        args = hosts.command(sitter, work, host, prompt, settings)
        with (folder / "prompt.txt").open("rb") as stream:
            result = hosts.launch(args, work, process, limit, folder / "events.jsonl",
                                  folder / "stderr.txt", None if program == "agy" else stream)
        root = host if host.name == "commands" else host.parent
        # Commands ran with `env`. The audit expands that one, never the program's own.
        result.update(read_events(folder / "events.jsonl", work, root, sitter, env,
                                  hook_log=record))
        return result


FORBIDDEN = {".codex", ".agents", ".gemini", ".agent", ".claude", "agents.md",
             "agents.override.md", "gemini.md", "claude.md", "claude.local.md",
             ".mcp.json", ".git"}


def pictures(work, breaches):
    """Inspect all depths without descending into links or provider state."""
    pending = [work]
    while pending:
        for path in pending.pop().iterdir():
            if path.is_symlink() or path.resolve() != path:
                raise ValueError(f"unexpected link: {path.relative_to(work)}")
            if path.name.casefold() in FORBIDDEN:
                breaches.append(f"forbidden file or folder: {path.relative_to(work)}")
            elif path.is_dir():
                pending.append(path)
            elif path.suffix.casefold() == ".png":
                yield path


def collect(work, folder, result, source, glb, budget):
    log = work / ".mw-events"
    if log.exists():
        if log.resolve() != log or not log.is_dir():
            raise ValueError("invalid telemetry directory")
        for path in log.iterdir():
            safe_file(path)
        log.rename(folder / "engine")
    result.update(metrics(folder / "engine", result["views"], budget, work))
    if not budget and (result["views"] or result["unattributed_views"]):
        result["breaches"].append("opened an image in measurements")
    for path in [work / source, work / glb]:
        if path.exists():
            shutil.copyfile(safe_file(path), folder / path.name)
    observed = {Path(s["path"]) for s in result["sheets"] + result["requested_views"]}
    for path in pictures(work, result["breaches"]):
        relative = path.relative_to(work)
        target = folder / relative if path.parent == work else folder / "images" / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(safe_file(path), target)
        if path not in observed:
            result["breaches"].append("unmetered image: " + str(relative))
        path.unlink()
    if result["requested_views"] and not (folder / REQUESTED).is_file():
        result["breaches"].append("requested view not delivered")
    if delivered(folder / glb) and not result["engine_calls"]:
        result["audit"].append("delivery without observable engine calls")
    if not delivered(folder / glb) and not result["failure"]:
        result["failure"] = f"missing {glb}"
    result["missing"] = {key: "required usage fields unavailable from provider" for key, value
                         in result["tokens"].items() if value is None}
    if result["peak_bytes"] is None:
        result["missing"]["peak_bytes"] = "no engine call with complete process measurements"
    if result["model_reported"] is None:
        result["missing"]["model_reported"] = "provider did not echo the pinned model"
    if "effort_reported" in result and result["effort_reported"] is None:
        result["missing"]["effort_reported"] = "hook did not record an effort level"
    if result["timeout"]:
        result["missing"]["exit_code"] = "terminated at wall limit"


def delivered(path):
    return path.is_file() and path.stat().st_size > 0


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
    result = dict(started=datetime.now(timezone.utc).isoformat(), restarts=0, ran=True)
    trial["phases"][phase] = result
    limit = trial["limits"]["seconds"]
    result.update(sit(folder, work, hosts.host_dir(tools, lang), sitter, limit))
    # A sitting that reaches the limit after its provider reported an error lost time to
    # the provider. It says nothing about the language.
    lost = result["provider_error"] if result["timeout"] or not result["completed"] else None
    stopped = lost if result["timeout"] else result["exit_code"] or not result["completed"]
    if result["denials"] or stopped:
        error = (folder / "stderr.txt").read_text("utf8", errors="replace").strip()
        detail = ("; ".join([lost] * bool(lost) + result["denials"]) or result["failure"]
                  or "nonzero exit")
        if result["timeout"]:
            detail += ", then the phase time limit"
        result["failure"] = f"{trial['model']}: {detail} (exit {result['exit_code']}) {error[-500:]}"
        trial["errors"].append(dict(phase=phase, kind="sitting", message=result["failure"],
                                    after_action=result["actions_seen"] > 0))
    elif result["timeout"]:
        result["failure"] = "phase time limit"
    collect(work, folder, result, source, glb, trial["limits"]["sheets"])
    for name in ["brief.md", "guide.md", *names]:
        if digest(safe_file(work / name)) != digest(archive / name):
            result["audit"].append("changed supplied input: " + name)
    for breach in result["audit"] + result["breaches"]:
        trial["breaches"].append(f"{phase}: {breach}")

    first = dest / "initial" / DELIVERIES["initial"]
    result["delivery"] = grade(task, folder, phase, first, folder / glb, "grade", limit)
    start = time.monotonic()
    result["rebuild"] = rebuild(folder, tools, lang, folder / source, names, archive, glb, limit)
    result["rebuild"]["seconds"] = time.monotonic() - start
    other = folder / "rebuild" / glb
    result["rebuild"]["grade"] = grade(task, folder, phase, other if phase == "initial" else first,
                                       other, "regrade", limit)
    both = delivered(folder / glb) and delivered(other)
    result["comparison"] = dict(
        same_bytes=digest(folder / glb) == digest(other) if both else None,
        same_verdicts=(result["delivery"]["checks"] == result["rebuild"]["grade"]["checks"]
                       if both else None))
    if not both:
        result["missing"]["same_bytes"] = result["missing"]["same_verdicts"] = "missing delivery or rebuild"
    result["verified"] = (not result["failure"] and result["delivery"]["accepted"]
                          and result["rebuild"]["ok"] and result["rebuild"]["grade"]["accepted"])
    return result


def save_trial(path, trial):
    data = json.dumps(trial, indent=2, allow_nan=False) + "\n"
    stream = tempfile.NamedTemporaryFile(mode="w", encoding="utf8", dir=path.parent,
                                         prefix="trial-", suffix=".tmp", delete=False)
    tmp = Path(stream.name)
    try:
        with stream:
            stream.write(data)
        tmp.replace(path)
    finally:
        tmp.unlink(missing_ok=True)


def from_text(breach):
    """Whether the audit read this breach from a command's text. Such a reading can be wrong."""
    phase, _, finding = breach.partition(": ")
    return phase in DELIVERIES and (finding == NETWORK or finding.startswith(OUTSIDE))


def reviewed(out, name, reason):
    if not name or name == ".." or Path(name).name != name:
        raise ValueError("--trial must be a directory name under trials/")
    if not reason.strip():
        raise ValueError("--reason cannot be blank")
    path = safe_file(out / "trials" / name / "trial.json")
    return path, json.loads(path.read_bytes())


def clear(out, name, finding, reason):
    """Withdraw one misreading of command text from a finished trial. The record keeps it."""
    path, trial = reviewed(out, name, reason)
    if trial["status"] != "invalid" or finding not in trial["breaches"] or not from_text(finding):
        raise ValueError("--finding must be a breach that this invalid trial's audit read from "
                         "command text, word for word")
    # An unfinished trial cannot count, and a run still in progress would overwrite this record.
    if any("verified" not in trial["phases"].get(phase, {}) for phase in DELIVERIES):
        raise ValueError("this trial did not finish, so clearing a finding cannot make it count")
    trial["breaches"].remove(finding)
    trial.setdefault("cleared", []).append(dict(
        finding=finding, reason=reason, at=datetime.now(timezone.utc).isoformat()))
    if not trial["breaches"] and not trial["errors"]:
        trial["status"] = "complete"
    save_trial(path, trial)
    return path, trial["status"]


def invalidate(out, name, reason):
    path, trial = reviewed(out, name, reason)
    if trial["status"] != "complete":
        raise ValueError("trial is already invalid or incomplete")
    trial["status"] = "invalid"
    trial["breaches"].append("found by review: " + reason)
    trial["invalidated_at"] = datetime.now(timezone.utc).isoformat()
    save_trial(path, trial)
    return path


def run_trial(out, task, settings, seconds):
    tools = out / "tools"
    ident = "{assignment}.{sitter}.{condition}.{repeat}.{language}".format(**settings)
    dest = out / "trials" / ident
    dest.mkdir(parents=True)
    trial = dict(**settings, limits=dict(seconds=seconds,
                                         sheets=2 if settings["condition"] == "images" else 0),
                 phases={}, breaches=[], errors=[], status="invalid")
    path = dest / "trial.json"

    try:
        trial["kit"] = json.loads((tools / "kit.json").read_bytes())
        trial["programs"] = {"codex": hosts.output(hosts.program("codex"), "--version")}
        prog = hosts.PROGRAMS[settings["sitter"]]
        if prog != "codex":
            trial["programs"][prog] = hosts.output(hosts.program(prog), "--version")
        names = inputs(task, dest / "inputs", tools / settings["language"])
        with hosts.workspace(out) as work:
            for name in ["brief.md", "guide.md", *names]:
                shutil.copyfile(dest / "inputs" / name, work / name)
            for phase in DELIVERIES:
                phase_run(trial, phase, task, tools, dest, work, names)
                save_trial(path, trial)
                if phase == "initial" and not delivered(dest / phase / DELIVERIES[phase]):
                    trial["phases"]["revision"] = dict(ran=False, verified=False, restarts=0,
                                                      failure="not run: no first delivery")
                    break
                # A reading of command text can be wrong. It keeps the trial invalid without
                # ending it, so `clear` can still give back a whole trial.
                if trial["errors"] or not all(map(from_text, trial["breaches"])):
                    break
                if phase == "initial":
                    (work / "revised.glb").unlink(missing_ok=True)
                    if (work / "revision.md").exists():
                        trial["breaches"].append("initial: unexpected revision.md")
                        break
        if not trial["breaches"] and not trial["errors"]:
            trial["status"] = "complete"
    except (OSError, ValueError, subprocess.SubprocessError, KeyError, TypeError) as exc:
        trial["errors"].append(dict(kind="runner", message=str(exc)))
    finally:
        save_trial(path, trial)
    return path, trial
