"""Read provider events, never treating command output or assistant prose as tool calls."""

from collections import Counter
import json
import os
from pathlib import Path, PureWindowsPath
import re
from urllib.parse import unquote, urlsplit

from .hosts import MODELS

TOKEN_FIELDS = {
    "input": ("input_tokens",),
    "cached": ("cached_input_tokens", "cache_read_tokens"),
    "output": ("output_tokens",),
    "reasoning": ("reasoning_output_tokens", "reasoning_tokens", "thinking_tokens"),
    "images": ("image_tokens", "image_input_tokens"),
    "total": ("total_tokens",),
}


def tokens(usage, sitter):
    result = {}
    for name, keys in TOKEN_FIELDS.items():
        result[name] = next((usage[k] for k in keys if isinstance(usage.get(k), int)), None)
    key = "cached_input_tokens" if sitter == "astra" else "cache_read_tokens"
    result["input_cached"] = usage.get(key) if isinstance(usage.get(key), int) else None
    uncached = result["input"]
    if sitter == "astra":
        cached = result["input_cached"]
        uncached = uncached - cached if None not in (uncached, cached) and uncached >= cached else None
    result["input_uncached"] = uncached
    return result


# Absolute, parent-relative and home-relative references, including inside shell scripts.
# Match the launcher's shell separately so its system path is never a user file access.
SHELL = re.compile(r'^"?[^"\n]*?[\\/](?:powershell|pwsh|bash|sh)(?:\.exe)?"?\s+'
                   r'(?:(?:-NoProfile|-NonInteractive|-NoLogo)\s+)*(?:-Command|-[lc]+)\s+', re.I)
# Inspect path-shaped operands, not every slash in Python source. Match the
# entire relative prefix so sub/../file is resolved from the right directory.
VARIABLE = re.compile(r"(?:\$(?:\{(?:env:)?(\w+)\}|(?:env:)?(\w+))|%(\w+)%)", re.I)
ROOTS = {"HOME", "HOMEDRIVE", "HOMEPATH", "USERPROFILE", "TMP", "TEMP", "TMPDIR",
         "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "ALLUSERSPROFILE", "SYSTEMROOT",
         "WINDIR", "CODEX_HOME", "MW_TRIAL_WORK"}
PATH = re.compile(r"""(?<![\w./\\)])(?:file://|(?<![\[{])[a-zA-Z]:|[\\/](?!\s)|~|"""
                  r"""(?:[\w.-]+[\\/])*\.\.(?=$|[\s'";|/\\)])|""" + VARIABLE.pattern +
                  r""")[^\s'";|<>),}]*""", re.I)
WEB = re.compile(r"""https?://|(?:^|[\s;|'"(])(?:curl|wget|iwr|irm|invoke-webrequest|"""
                 r"invoke-restmethod|ssh|scp|git\s+(?:fetch|pull|clone))\b", re.I)
DENIED = re.compile(r"access (?:is )?denied|permission (?:denied|check failed)|operation not permitted|"
                    r"unauthori[sz]edaccess|(?:sandbox|policy|permission).{0,70}(?:refus|block|deni|forbid)|"
                    r"(?:refus|block|deni|forbid).{0,70}(?:sandbox|policy|permission)", re.I)
FILE_KEY = re.compile(r"(?:path|file|directory|folder|cwd|target|uri|root|location)s?$", re.I)


def resolve_path(value, work, env):
    """Resolve a local operand in the sitting's environment. Never probe a share."""
    path = value.strip('"\'')
    if path.lower().startswith("file:"):
        uri = urlsplit(path)
        if uri.netloc and uri.netloc.lower() != "localhost":
            return None
        path = unquote(uri.path)
        if os.name == "nt" and re.match(r"^/[a-zA-Z]:/", path):
            path = path[1:]
    elif "://" in path:
        return None
    roots = {key.upper(): value for key, value in (env or {}).items() if key.upper() in ROOTS}
    if path.startswith("~"):
        if len(path) > 1 and path[1] not in "/\\":
            return None
        path = "$HOME" + path[1:]

    def expand(match):
        name = next(s for s in match.groups() if s)
        return roots.get(name.upper(), match[0])

    path = VARIABLE.sub(expand, path)
    if VARIABLE.search(path) or path.startswith(("\\\\", "//")):
        return None
    windows = PureWindowsPath(path)
    if windows.drive and (os.name != "nt" or not windows.is_absolute()):
        return None
    try:
        return (work / path.replace("\\", "/")).resolve()
    except (ValueError, OSError, RuntimeError):
        return None


def allowed(target, work, host, env):
    if target is None:
        return False
    directory = next((v for k, v in (env or {}).items() if k.upper() == "HOME"), None)
    if directory:
        home = Path(directory)
        # A fresh home can contain credentials as well as agy's long-output files.
        if target.is_relative_to(home / ".codex"):
            return False
        if target.is_relative_to(home):
            return True
    return any(target.is_relative_to(root) for root in (work, host, host.parent / "runtime"))


def local_path(value, work, host, env):
    """Explicit tool file arguments always require an allowed location."""
    target = resolve_path(value, work, env)
    return target if allowed(target, work, host, env) else None


def needs_review(value, target):
    """A missing command operand may be code, or a file gone by audit time."""
    if target is None or value.startswith("~") or VARIABLE.match(value):
        return False
    if ".." in PureWindowsPath(value).parts:
        return False
    parts = [part.casefold() for part in target.parts[1:]]
    if parts and parts[0] in {"users", "home", "root", "temp", "tmp", "programdata"}:
        return False
    if parts[:2] in (["windows", "temp"], ["var", "tmp"]):
        return False
    if any(part in {".codex", ".ssh", ".aws", ".gnupg", "appdata", "auth.json"}
           for part in parts):
        return False
    return not target.exists()


def audit_command(command, work, host, env=None, *, for_review=None):
    script = SHELL.sub("", command)
    # Codex quotes the shell argv for display, including backslashes.
    if script != command:
        script = script.replace(r'\"', '"').replace("\\\\", "\\")
    if WEB.search(script):
        yield "web or network command"
    # Literal slash substitutions are not root-directory or share accesses.
    script = re.sub(r"""(?i)-replace\s+['"][\\/]+['"]\s*,\s*['"][\\/]+['"]""", "", script)
    # Keep spaces inside quoted absolute paths when testing whether they exist.
    script = re.sub(r"""(['"])(?:[A-Za-z]:)?[\\/][^'"\r\n;|]*\1""",
                    lambda m: m[0].replace(" ", "\x01"), script)
    for root in (work, host, *(Path(env[k]) for k in ("HOME",) if env and k in env)):
        for spelling in (str(root), root.as_posix()):
            script = script.replace(spelling, spelling.replace(" ", "\x01"))
    for match in PATH.finditer(script):
        value = match[0].replace("\x01", " ")
        var = VARIABLE.match(value)
        if var and next(s for s in var.groups() if s).upper() not in ROOTS:
            continue  # Local shell variable, no known path.
        if re.fullmatch(r"\\(?:[nrt]|[sSdDwW][+*?]?)", value):
            continue
        if re.fullmatch(r"/\d+(?:\.\d+)?", value) and not Path(value).exists():
            continue
        if value.lower() in ("/c", "/b") and re.search(
                r"(?i)\b(?:cmd(?:\.exe)?|dir)\s+$", script[:match.start()]):
            continue
        target = resolve_path(value, work, env)
        if allowed(target, work, host, env):
            continue
        if needs_review(value, target):
            if for_review is not None:
                for_review[(value, command)] = dict(path=value, command=command)
        else:
            yield f"command outside workspace, tools and fresh home: {value}"


def fields(value, key=""):
    if isinstance(value, dict):
        for name, item in value.items():
            yield from fields(item, name)
    elif isinstance(value, list):
        for item in value:
            yield from fields(item, key)
    elif isinstance(value, str):
        yield key, value


def read_events(events, work, host, sitter, env=None):
    with events.open("rb") as stream:
        return parse(stream, work, host, sitter, env)


def parse(stream, work, host, sitter, env=None):
    usage, reasons, views, denials = {}, [], [], []
    for_review = {}  # The same command can appear in both start and completion events.
    steps = {}
    unattributed_views = 0
    completed, failure, observed_model = False, None, None
    actions = 0
    for index, line in enumerate(stream, 1):
        try:
            event = json.loads(line)
            if not isinstance(event, dict):
                raise ValueError("event is not an object")
        except (ValueError, UnicodeDecodeError):
            reasons.append(f"unreadable event {index}")
            continue
        kind = event.get("type", event.get("event"))
        if kind in ("turn.completed", "result"):
            result = event.get("result", event)
            usage = result.get("usage") or {}
            if result.get("denied_actions"):
                denials.append("provider reported denied actions")
            completed = result.get("status", "SUCCESS") == "SUCCESS"
            if not completed:
                failure = result.get("error") or result.get("status")
        if kind in ("turn.failed", "error"):
            failure = str(event.get("error", event.get("message")))
        if kind == "init":
            observed_model = event.get("init", {}).get("model")
            if event["init"].get("permission_mode") != "proceed-in-sandbox":
                reasons.append("Neon did not confirm proceed-in-sandbox")
        if event.get("model"):
            observed_model = event["model"]

        if kind == "step_update":
            step = event["step_update"]
            if step.get("usage") and step.get("state") == "DONE":
                steps[step["step_index"]] = step["usage"]
            if step.get("subagent_info"):
                reasons.append("subagent used")
            info = step.get("tool_info") or {}
            name = info.get("name") or step.get("tool_name", "")
            params = info.get("parameters") or {}
            diagnostic = str(info.get("error") or "")
            if name == "run_command":
                diagnostic += "\n" + (info.get("output") or "")
            success = step.get("state") == "DONE" and not info.get("error")
        elif kind in ("item.started", "item.updated", "item.completed"):
            item = event["item"]
            name = item.get("type", "")
            if name == "tool_call":
                name = item.get("tool", "")
            params = item
            diagnostic = str(item.get("error") or "")
            if item.get("exit_code") or item.get("status") == "failed":
                diagnostic += "\n" + (item.get("aggregated_output") or "")
            success = kind == "item.completed" and item.get("status", "completed") == "completed"
        else:
            continue
        name = name.lower()
        if not name or name in ("agent_message", "reasoning", "todo_list", "plan_update"):
            continue
        actions += 1
        if DENIED.search(diagnostic):
            denials.append(f"{name} refused: {diagnostic.strip()[:240]}")
        if re.search("web|url|browser|mcp|subagent|collab|search_online|fetch|generate_image|"
                     "send_message|schedule|marketplace|resource|plugin|run_workflow", name):
            reasons.append(f"external tool: {name}")
        opened = False
        for key, value in fields(params):
            if key.lower() in ("command", "commandline", "cmd", "script"):
                reasons.extend(audit_command(value, work, host, env, for_review=for_review))
            elif FILE_KEY.search(key):
                path = local_path(value, work, host, env)
                if path is None:
                    reasons.append(f"{name} outside workspace and tools: {value}")
                elif success and name in ("view_image", "view_file", "open_image", "read_file"):
                    if path.suffix.lower() == ".png":
                        views.append(str(path))
                        opened = True
            elif "url" in key.lower():
                reasons.append(f"web request: {name}")
        if success and name in ("view_image", "open_image") and not opened:
            unattributed_views += 1
    if observed_model and observed_model != MODELS[sitter]:
        reasons.append(f"unexpected model {observed_model}, expected {MODELS[sitter]}")
    if sitter == "neon" and completed and not observed_model:
        reasons.append("missing Neon model and sandbox initialization event")
    if not completed and not failure:
        failure = "no terminal success event"
    partial = not usage and bool(steps)
    if partial:
        # agy reports deltas per step. Count the last DONE update of each step once.
        totals = Counter()
        for data in steps.values():
            totals.update({k: v for k, v in data.items() if isinstance(v, int)})
        usage = dict(totals)
    return dict(tokens=tokens(usage, sitter), reported_usage=usage, tokens_partial=partial,
                actions_seen=actions, denials=list(dict.fromkeys(denials)),
                for_review=list(for_review.values()),
                unattributed_views=unattributed_views,
                model_reported=observed_model, views=views, completed=completed,
                failure=failure if not completed else None, audit=list(dict.fromkeys(reasons)))


REQUESTED = "requested.png"


def metrics(log, views, budget, work=None):
    calls, sheets, breaches = [], [], []
    for entry in sorted(log.glob("*.json")):
        record = json.loads(entry.read_text(encoding="utf8"))
        calls.append(record)
        if record["action"] == "sheet" and record["ok"]:
            viewed = True if record.get("path") in views else None
            sheets.append(dict(path=record.get("path"), copy=record.get("copy"), viewed=viewed))
        if record["action"] in ("request", "serve", "review", "pins", "review-server"):
            breaches.append("unmetered or interactive interface: " + record["action"])
    counts = Counter(sheet["path"] for sheet in sheets)
    for sheet in sheets:
        if counts[sheet["path"]] > 1:
            sheet["viewed"] = None
        if sheet["viewed"] is None:
            sheet["view_missing"] = "no unambiguous successful image open in provider events"
    requested = []
    if work is not None:
        requested = [s for s in sheets if Path(s["path"]) == work / REQUESTED]
        sheets = [s for s in sheets if Path(s["path"]) != work / REQUESTED]
    if len(requested) > 1:
        breaches.append("more than one requested view")
    if len(sheets) > budget:
        breaches.append(f"sheet count {len(sheets)} exceeds limit {budget}")
    runs = [r for r in calls if r["action"] == "run"]
    peaks = [r.get("peak_bytes") for r in calls]
    peak = max(peaks) if peaks and all(peaks) else None
    return dict(runs=len(runs), failed_runs=sum(not r["ok"] for r in runs),
                peak_bytes=peak, sheet_count=len(sheets), sheets=sheets, breaches=breaches,
                requested_views=requested, engine_calls=calls)
