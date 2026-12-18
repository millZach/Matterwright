"""Read provider events, never treating command output or assistant prose as tool calls."""

import json
import os
from pathlib import Path, PureWindowsPath
import re

from .hosts import MODELS

TOKEN_FIELDS = {
    "input": ("input_tokens",),
    "cached": ("cached_input_tokens", "cache_read_tokens"),
    "output": ("output_tokens",),
    "reasoning": ("reasoning_output_tokens", "reasoning_tokens", "thinking_tokens"),
    "images": ("image_tokens", "image_input_tokens"),
    "total": ("total_tokens",),
}


def tokens(usage):
    result = {}
    for name, keys in TOKEN_FIELDS.items():
        result[name] = next((usage[k] for k in keys if isinstance(usage.get(k), int)), None)
    return result


# Absolute, parent-relative and home-relative references, including inside shell scripts.
# Match the launcher's shell separately so its system path is never a user file access.
SHELL = re.compile(r'^"?[^"\n]*?[\\/](?:powershell|pwsh|bash|sh)(?:\.exe)?"?\s+'
                   r'(?:(?:-NoProfile|-NonInteractive|-NoLogo)\s+)*(?:-Command|-[lc]+)\s+', re.I)
PATH = re.compile(r"""(?<![\w.])(?:[a-zA-Z]:[\\/]|[\\/]{1,2}(?!\s)|~[\\/]|(?:\.\.[\\/])+|"""
                  r"""\.\.(?=$|[\s'";]))[^\s'";|<>),}]*""")
WEB = re.compile(r"https?://|(?:^|[\s;|])(?:curl|wget|iwr|irm|invoke-webrequest|"
                 r"invoke-restmethod|ssh|scp|git\s+(?:fetch|pull|clone))\b", re.I)
ENV = re.compile(r"(?i)(?:\$(?:env:)?(?:home|userprofile|appdata|temp|tmp|codex_home)\b|"
                 r"%(?:userprofile|appdata|temp|tmp|codex_home)%)")
FILE_KEY = re.compile(r"(?:path|file|directory|folder|cwd|target|uri|root|location)s?$", re.I)


def external(path, work, host):
    path = path.strip('"\'').removeprefix("file://")
    if ENV.search(path) or path.startswith("~") or path.startswith(("\\\\", "//")):
        return True
    if os.name != "nt" and PureWindowsPath(path).drive:
        return True
    try:
        target = (work / path.replace("\\", "/")).resolve()
        return not (target.is_relative_to(work) or target.is_relative_to(host))
    except (ValueError, OSError, RuntimeError):
        return True


def audit_command(command, work, host):
    script = SHELL.sub("", command)
    # Codex displays the shell's argv quoted for the terminal, even in JSON.
    # Remove that layer before interpreting .\\file or an embedded JSON literal.
    if script != command:
        script = script.replace(r'\"', '"').replace("\\\\", "\\")
    if WEB.search(script):
        yield "web or network command"
    if ENV.search(script):
        yield "command references a private or temporary directory"
    # Protect allowed roots containing spaces while retaining any subsequent traversal.
    for root in (work, host):
        for spelling in (str(root), root.as_posix()):
            script = script.replace(spelling, spelling.replace(" ", "\x01"))
    for match in PATH.finditer(script):
        value = match[0].replace("\x01", " ")
        if re.fullmatch(r"//?\d+(?:\.\d+)?", value) and match.start() and script[match.start()-1] in ")]":
            continue  # Numeric division after a function call or subscript.
        if external(value, work, host):
            yield f"command outside workspace and tools: {value}"


def fields(value, key=""):
    if isinstance(value, dict):
        for name, item in value.items():
            yield from fields(item, name)
    elif isinstance(value, list):
        for item in value:
            yield from fields(item, key)
    elif isinstance(value, str):
        yield key, value


def read_events(events, work, host, sitter):
    with events.open("rb") as stream:
        return parse(stream, work, host, sitter)


def parse(stream, work, host, sitter):
    usage, reasons, views = {}, [], []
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
                reasons.append("session reported denied actions")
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
            if step.get("subagent_info"):
                reasons.append("subagent used")
            info = step.get("tool_info") or {}
            name = info.get("name") or step.get("tool_name", "")
            params = info.get("parameters") or {}
            if name == "run_command" and "Access is denied." in info.get("output", ""):
                reasons.append("sandbox denied command: " + params.get("CommandLine", "")[:120])
            success = step.get("state") == "DONE" and not info.get("error")
        elif kind in ("item.started", "item.updated", "item.completed"):
            item = event["item"]
            name = item.get("type", "")
            if name == "tool_call":
                name = item.get("tool", "")
            params = item
            success = kind == "item.completed" and item.get("status", "completed") == "completed"
        else:
            continue
        name = name.lower()
        if not name or name in ("agent_message", "reasoning", "todo_list", "plan_update"):
            continue
        actions += 1
        if re.search("web|url|browser|mcp|subagent|collab|search_online|fetch|generate_image|"
                     "send_message|schedule|marketplace|resource|plugin|run_workflow", name):
            reasons.append(f"external tool: {name}")
        for key, value in fields(params):
            if key.lower() in ("command", "commandline", "cmd", "script"):
                reasons.extend(audit_command(value, work, host))
            elif FILE_KEY.search(key):
                if external(value, work, host):
                    reasons.append(f"{name} outside workspace and tools: {value}")
                elif success and name in ("view_image", "view_file", "open_image"):
                    views.append(str((work / value).resolve()))
            elif "url" in key.lower():
                reasons.append(f"web request: {name}")
    if observed_model and observed_model != MODELS[sitter]:
        reasons.append(f"unexpected model {observed_model}, expected {MODELS[sitter]}")
    if sitter == "neon" and completed and not observed_model:
        reasons.append("missing Neon model and sandbox initialization event")
    if not completed and not failure:
        failure = "no terminal success event"
    return dict(tokens=tokens(usage), reported_usage=usage, actions_seen=actions,
                model_reported=observed_model, views=views, completed=completed,
                failure=failure if not completed else None, audit=list(dict.fromkeys(reasons)))


def metrics(log, views, budget):
    calls, sheets, breaches = [], [], []
    for entry in sorted(log.glob("*.json")):
        record = json.loads(entry.read_text(encoding="utf8"))
        calls.append(record)
        if record["action"] == "sheet" and record["ok"]:
            viewed = True if record.get("path") in views else None
            sheets.append(dict(path=record.get("path"), copy=record.get("copy"), viewed=viewed))
        if record["action"] in ("request", "serve", "review", "pins", "review-server"):
            breaches.append("unmetered or interactive interface: " + record["action"])
    if len(sheets) > budget:
        breaches.append(f"sheet count {len(sheets)} exceeds limit {budget}")
    for sheet in sheets:
        if sum(s["path"] == sheet["path"] for s in sheets) > 1:
            sheet["viewed"] = None
        if sheet["viewed"] is None:
            sheet["view_missing"] = "no unambiguous successful image open in provider events"
    runs = [r for r in calls if r["action"] == "run"]
    peaks = [r.get("peak_bytes") for r in calls]
    peak = max(peaks) if peaks and all(peaks) else None
    return dict(runs=len(runs), failed_runs=sum(not r["ok"] for r in runs),
                peak_bytes=peak, sheet_count=len(sheets), sheets=sheets, breaches=breaches,
                engine_calls=calls)
