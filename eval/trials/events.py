"""Read provider events, never treating command output or assistant prose as tool calls."""

from collections import Counter
import json
import os
from pathlib import Path, PureWindowsPath
import re
from urllib.parse import unquote, urlsplit

from . import hosts
from .hosts import EFFORTS, MODELS, PROGRAMS
from .observe import WITHHELD

TOKEN_FIELDS = {
    "input": ("input_tokens",),
    "cached": ("cached_input_tokens", "cache_read_tokens", "cache_read_input_tokens"),
    "output": ("output_tokens",),
    "reasoning": ("reasoning_output_tokens", "reasoning_tokens", "thinking_tokens"),
    "images": ("image_tokens", "image_input_tokens"),
    "total": ("total_tokens",),
}


def whole(value):
    return isinstance(value, int) and not isinstance(value, bool)


def tokens(usage, sitter):
    if PROGRAMS[sitter] == "claude":
        raw_input = usage.get("input_tokens") if whole(usage.get("input_tokens")) else None
        cache_create = (usage.get("cache_creation_input_tokens")
                        if whole(usage.get("cache_creation_input_tokens")) else None)
        cache_read = (usage.get("cache_read_input_tokens")
                      if whole(usage.get("cache_read_input_tokens")) else None)
        output = usage.get("output_tokens") if whole(usage.get("output_tokens")) else None
        details = usage.get("output_tokens_details")
        reasoning = (details.get("thinking_tokens")
                     if isinstance(details, dict) and whole(details.get("thinking_tokens")) else None)
        uncached = raw_input + cache_create if None not in (raw_input, cache_create) else None
        total = (uncached + cache_read + output
                 if None not in (uncached, cache_read, output) else None)
        return dict(input=raw_input, cached=cache_read, output=output, reasoning=reasoning,
                    images=None, total=total, input_cached=cache_read, input_uncached=uncached)
    result = {}
    for name, keys in TOKEN_FIELDS.items():
        result[name] = next((usage[k] for k in keys if whole(usage.get(k))), None)
    agy = PROGRAMS[sitter] == "agy"
    key = "cache_read_tokens" if agy else "cached_input_tokens"
    result["input_cached"] = usage.get(key) if whole(usage.get(key)) else None
    uncached = result["input"]
    if not agy:
        cached = result["input_cached"]
        uncached = uncached - cached if None not in (uncached, cached) and uncached >= cached else None
    result["input_uncached"] = uncached
    return result


# Absolute, parent-relative and home-relative references, including inside shell scripts.
# Match the launcher's shell separately so its system path is never a user file access.
SHELL = re.compile(r'^(?:"[^"\n]*[\\/](?:powershell|pwsh|bash|sh)(?:\.exe)?"|'
                   r'[^"\s;|&]*[\\/](?:powershell|pwsh|bash|sh)(?:\.exe)?)\s+'
                   r'(?:(?:-NoProfile|-NonInteractive|-NoLogo)\s+)*(?:-Command|-[lc]+)\s+', re.I)
# A braced environment reference stays together even though braces end shell words.
VARIABLE = re.compile(r"(?:\$(?:\{(?:env:)?(\w+)\}|(?:env:)?(\w+))|%(\w+)%)", re.I)
PROTECTED = {"HOME", "HOMEDRIVE", "HOMEPATH", "USERPROFILE", "TMP", "TEMP", "TMPDIR",
             "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "ALLUSERSPROFILE", "SYSTEMROOT",
             "WINDIR", "CODEX_HOME", "MW_TRIAL_WORK", "CLAUDE_CONFIG_DIR",
             "CLAUDE_CODE_TMPDIR", "CLAUDE_CODE_OAUTH_TOKEN"}
HOME_PRIVATE = (".codex", ".claude", hosts.CLAUDE_TMP, hosts.CLAUDE_PRIVATE)
EXTERNAL_TOOL = ("web|url|browser|mcp|subagent|collab|search_online|fetch|generate_image|"
                 "send_message|schedule|marketplace|resource|plugin|run_workflow")
BREAKS = r"\s;|&<>(){},\x60'\""
WORD = re.compile(rf"(?:{VARIABLE.pattern}|[^{BREAKS}])+", re.I)
# Keep relative prefixes so sub/../file resolves from the right directory.
PATH = re.compile(r"(?<![\w./\\])(?:file://|(?<!-)[a-z]:|[\\/]|~|(?:[\w.-]+[\\/]+)*\.\.(?=$|[\\/])|"
                  + VARIABLE.pattern + r")", re.I)
WEB = re.compile(rf"https?://|(?:^|[{BREAKS}])(?:curl|wget|iwr|irm|invoke-webrequest|"
                 r"invoke-restmethod|ssh|scp|git\s+(?:fetch|pull|clone))\b", re.I)
DENIED = re.compile(r"access (?:is )?denied|permission (?:denied|check failed)|operation not permitted|"
                    r"unauthori[sz]edaccess|(?:sandbox|policy|permission).{0,70}(?:refus|block|deni|forbid)|"
                    r"(?:refus|block|deni|forbid).{0,70}(?:sandbox|policy|permission)", re.I)
FILE_KEY = re.compile(r"(?:path|file|directory|folder|cwd|target|uri|root|location)s?$", re.I)
COMMAND_KEYS = ("command", "commandline", "cmd", "script")


def variable_name(match):
    return next(s.upper() for s in match.groups() if s)


def expand_path(value, work, env):
    path = value.strip('"\'')
    if path.lower().startswith("file:"):
        uri = urlsplit(path)
        if uri.netloc and uri.netloc.lower() != "localhost":
            return None
        path = unquote(uri.path)
        if re.match(r"^/[a-zA-Z]:/", path):
            path = path[1:]
    elif re.match(r"\w{2,}://", path):
        return None
    roots = {key.upper(): value for key, value in (env or {}).items()}
    roots["PWD"] = str(work)
    if path.startswith("~"):
        if len(path) > 1 and path[1] not in "/\\":
            return None
        path = "$HOME" + path[1:]
    return VARIABLE.sub(lambda m: roots.get(variable_name(m), m[0]), path)


def resolve_path(path, work):
    """Never probe a share, a drive-relative path or a foreign drive."""
    if path is None or VARIABLE.search(path) or re.match(r"[\\/]{2}", path):
        return None
    windows = PureWindowsPath(path)
    if windows.drive and (os.name != "nt" or not windows.is_absolute()):
        return None
    try:
        return (work / path.replace("\\", "/")).resolve()
    except (ValueError, OSError, RuntimeError):
        return None


def saved_output(target, work):
    """Claude Code keeps a long tool result in its profile and tells the model where.

    The folder is named after the workspace, so it holds this sitting's own output alone.
    """
    parts = [part.casefold() for part in target.parts]
    name = re.sub(r"[^A-Za-z0-9]", "-", str(work)).casefold()
    return len(parts) > 5 and (parts[-5], parts[-4], parts[-2]) == ("projects", name, "tool-results")


def allowed(target, work, host, env):
    if target is None:
        return False
    if saved_output(target, work):
        return True
    directory = next((v for k, v in (env or {}).items() if k.upper() == "HOME"), None)
    if directory:
        home = Path(directory)
        # A fresh home can contain credentials, hook config and agy's long-output files.
        if any(target.is_relative_to(home / name) for name in HOME_PRIVATE):
            return False
        if target.is_relative_to(home):
            return True
    return any(target.is_relative_to(root) for root in (work, host, host.parent / "runtime"))


def local_path(value, work, host, env):
    """Explicit tool file arguments always require an allowed location."""
    target = resolve_path(expand_path(value, work, env), work)
    return target if allowed(target, work, host, env) else None


def drive_exists(letter):
    if os.name != "nt":
        return False
    # Query assigned letters only. Statting the root could contact a mapped share.
    import ctypes
    return bool(ctypes.windll.kernel32.GetLogicalDrives() & (1 << (ord(letter.upper()) - ord("A"))))


def protected_path(path):
    parts = [part.casefold() for part in path.parts[1:]]
    if parts and parts[0] in {"users", "home", "root", "temp", "tmp", "programdata"}:
        return True
    if parts[:2] in (["windows", "temp"], ["var", "tmp"]):
        return True
    return any(part in {*HOME_PRIVATE, ".credentials.json", ".ssh", ".aws", ".gnupg", "appdata",
                        "auth.json"} for part in parts)


def exists(target):
    try:
        return target.exists()
    except (OSError, ValueError):
        return False


def shown_argument(text):
    """Undo the quoting around one displayed shell argument. None if it is not one."""
    out, i = [], 0
    while i < len(text):
        if text[i] == "'":
            end = text.find("'", i + 1)
            if end < 0:
                return None
            out.append(text[i + 1:end])
            i = end + 1
        elif text[i] == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                if text[i] == "\\" and text[i + 1:i + 2] in ('"', "\\", "$", "`"):
                    i += 1
                out.append(text[i])
                i += 1
            if i == len(text):
                return None
            i += 1
        else:
            return None
    return "".join(out)


CLEAN, REVIEW, BREACH = range(3)
# What the audit concludes from a command's text alone. Either can be a misreading.
NETWORK = "web or network command"
OUTSIDE = "command outside workspace, tools and fresh home: "


def classify(value, work, host, env):
    # A tilde directly before a name can be a complement (~mask, ~x/2), an
    # approximate figure (~3 mm/s) or another user's home. Only a person can tell.
    if re.match(r"~[^\\/]", value.strip('"\'')):
        return REVIEW
    path = expand_path(value, work, env)
    if path is None:  # An explicit remote URI.
        return BREACH
    if re.fullmatch(r"\\(?:[nrt]|[sSdDwW][+*?]?)|[\\/]{2,}|/dev/(?:null|stdin|stdout|stderr|tty)", path):
        return CLEAN
    # Integer division after a bracket, as in len(x)//2. Treat it like /2.
    division = re.fullmatch(r"//(\d+(?:\.\d+)?)", path)
    if division:
        target = resolve_path("/" + division[1], work)
        return REVIEW if target is None or exists(target) else CLEAN
    # A root alone, or with one dot: `ls /`, or a regular expression's escaped dot in '\.'.
    if path in ("/", "\\", "/.", "\\.") or re.match(r"[\\/]{2}", path):
        return REVIEW
    if re.match(r"[a-zA-Z]:(?![\\/])", path):
        return REVIEW if drive_exists(path[0]) else CLEAN

    # A local variable alone may be an object or member access. Only an
    # unknown leading root makes the location of a following escape ambiguous.
    unknown = VARIABLE.search(path)
    if unknown:
        if variable_name(unknown) in PROTECTED:
            return BREACH
        if unknown.start() == 0:
            return REVIEW if re.search(r"[\\/]", path[unknown.end():]) else CLEAN

    target = resolve_path(path, work)
    if allowed(target, work, host, env):
        return CLEAN
    spelling = PureWindowsPath(path)
    root = VARIABLE.match(value)
    if (".." in spelling.parts or value.startswith("~") or protected_path(target or spelling)
            or (root and variable_name(root) in PROTECTED)):
        return BREACH
    if target is not None and exists(target):
        return BREACH
    if re.fullmatch(r"/\d+(?:\.\d+)?", path):
        return CLEAN
    return REVIEW


def audit_command(command, work, host, env=None, *, for_review=None):
    script = SHELL.sub("", command)
    # Codex shows a Windows command as quoted arguments: the shell's own path has
    # doubled backslashes and the script is one argument of quoted pieces.
    if "\\\\" in command[:len(command) - len(script)]:
        shown = shown_argument(script.strip())
        script = script.replace(r'\"', '"') if shown is None else shown
    if WEB.search(script):
        yield NETWORK
    # Consume only matched quote pairs. Leave a word boundary on either side.
    script = re.sub(r"""(?i)-replace\s+(['"])[\\/]+\1\s*,\s*(['"])[\\/]+\2""", " ", script)
    for word in WORD.finditer(script):
        if re.search(r"https?://", word[0], re.I):
            continue  # Already recorded as a web request, not a share.
        start = PATH.search(word[0])
        if not start:
            continue
        pos = word.start() + start.start()
        value = script[pos:word.end()]
        # One backslash directly before a quote escapes the quote. A pair is a backslash.
        tail = len(value) - len(value.rstrip("\\"))
        if tail % 2 and script[word.end():word.end()+1] in ("'", '"'):
            value = value[:-1]
            if not value:
                continue
        if value.lower() in ("/c", "/b") and re.search(
                r"(?i)\b(?:cmd(?:\.exe)?|dir)\s+$", script[:pos]):
            continue
        # Two dots glued between a pair of brackets are PowerShell's range operator or printed
        # text far more often than a parent folder: $rows[($r*16)..($r*16+15)], "{0}..{1}".
        glued = script[pos - 1:pos] + script[word.end():word.end() + 1] in (")(", "}{")
        result = REVIEW if value == ".." and glued else classify(value, work, host, env)
        # A quoted path can contain spaces, or be the start of a whole script. The
        # whole text counts only when it names something outside that exists.
        if pos and script[pos - 1] in ("'", '"'):
            end = script.find(script[pos - 1], word.end())
            if end > word.end():
                quoted = script[pos:end]
                target = resolve_path(expand_path(quoted, work, env), work)
                if target is not None and not allowed(target, work, host, env):
                    if exists(target):
                        value, result = quoted, BREACH
                    elif result == REVIEW:
                        value = quoted
        if result == BREACH:
            yield OUTSIDE + value
        elif result == REVIEW and for_review is not None:
            for_review[(value, command)] = dict(path=value, command=command)


def fields(value, key=""):
    if isinstance(value, dict):
        for name, item in value.items():
            yield from fields(item, name)
    elif isinstance(value, list):
        for item in value:
            yield from fields(item, key)
    elif isinstance(value, str):
        yield key, value


def glob_start(pattern):
    """The folder a glob pattern starts in: its text up to the last separator before a wildcard."""
    wild = re.search(r"[*?\[{]", pattern)
    if not wild:
        return pattern
    head = pattern[:wild.start()]
    return head[:max(head.rfind("/"), head.rfind("\\")) + 1]


def read_events(events, work, host, sitter, env=None, hook_log=None):
    with events.open("rb") as stream:
        return parse(stream, work, host, sitter, env, hook_log=hook_log)


def result_text(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(b.get("text", "") for b in content
                         if isinstance(b, dict) and isinstance(b.get("text"), str))
    return ""


def parse_claude(stream, work, host, sitter, env=None, hook_log=None):
    usage, model_usage, reasons, views, denials = {}, None, [], [], []
    for_review, messages, calls, pending_views, refusals = {}, {}, {}, {}, {}
    denied_ids, shell_ran, unattributed = set(), set(), 0
    completed, failure, observed_model, seen_init = False, None, None, False
    reported, actions = None, 0
    for index, line in enumerate(stream, 1):
        try:
            event = json.loads(line)
            if not isinstance(event, dict):
                raise ValueError("event is not an object")
        except (ValueError, UnicodeDecodeError):
            reasons.append(f"unreadable event {index}")
            continue
        kind = event.get("type")
        if kind == "rate_limit_event":
            info = event.get("rate_limit_info")
            if isinstance(info, dict) and info.get("status") == "rejected":
                reported = f"rate limit rejected: {info.get('rateLimitType') or 'unnamed window'}"
            continue
        if kind == "system":
            sub = event.get("subtype")
            if sub == "init":
                seen_init = True
                model = event.get("model")
                if model:
                    observed_model = model
                    if model != MODELS[sitter]:
                        reasons.append(f"unexpected model {model}, expected {MODELS[sitter]}")
                else:
                    reasons.append(f"missing {sitter.capitalize()} model in initialization event")
                if event.get("permissionMode") != "dontAsk":
                    reasons.append(f"{sitter.capitalize()} did not confirm dontAsk permission mode")
                if event.get("mcp_servers") != []:
                    reasons.append(f"{sitter.capitalize()} reported unexpected MCP servers")
                tools = event.get("tools")
                if (not isinstance(tools, list) or len(tools) != len(set(tools))
                        or set(tools) != set(hosts.claude_tools())):
                    reasons.append(f"{sitter.capitalize()} did not confirm expected tools")
            elif sub == "permission_denied":
                tool = event.get("tool_name") or "tool"
                msg = str(event.get("message") or event.get("decision_reason")
                          or "permission denied").strip()[:240]
                denials.append(f"{tool} denied: {msg}")
                if event.get("tool_use_id"):
                    denied_ids.add(event["tool_use_id"])
            elif sub == "api_retry":
                # The program retries by itself, so the sitting can still finish.
                detail = event.get("error") or event.get("error_status") or "no response"
                reported = f"request retried: {detail}"
            elif sub == "task_started" and event.get("is_backgrounded"):
                reasons.append("background command")
        elif kind == "assistant":
            msg = event.get("message") or {}
            msg_model = msg.get("model")
            is_api_error = bool(event.get("is_api_error_message"))
            if is_api_error or event.get("error"):
                reported = str(event.get("error") or result_text(msg.get("content"))
                               or "provider error without a message")
            if not (is_api_error and msg_model == "<synthetic>"):
                if msg_model and observed_model is None:
                    observed_model = msg_model
                if msg_model != MODELS[sitter]:
                    reasons.append(f"unexpected model {msg_model}, expected {MODELS[sitter]}")
            msg_usage = msg.get("usage")
            if isinstance(msg_usage, dict) and not is_api_error:
                messages[msg.get("id") or f"line-{index}"] = msg_usage
            for block in msg.get("content") or []:
                if not isinstance(block, dict) or block.get("type") != "tool_use":
                    continue
                actions += 1
                name = str(block.get("name") or "").lower()
                params = block.get("input") if isinstance(block.get("input"), dict) else {}
                call_id = block.get("id")
                if call_id:
                    calls[call_id] = (name, params)
                if params.get("run_in_background"):
                    reasons.append("background command")
                if re.search(EXTERNAL_TOOL, name) or name in ("agent", "task"):
                    reasons.append(f"external tool: {name}")
                for key, value in fields(params):
                    if key.lower() in COMMAND_KEYS:
                        reasons.extend(audit_command(value, work, host, env, for_review=for_review))
                    elif FILE_KEY.search(key):
                        path = local_path(value, work, host, env)
                        if path is None:
                            reasons.append(f"{name} outside workspace and tools: {value}")
                        elif name == "read" and path.suffix.lower() == ".png" and call_id:
                            pending_views[call_id] = str(path)
                    elif name == "glob" and key.lower() == "pattern":
                        start = glob_start(value)
                        if start and local_path(start, work, host, env) is None:
                            reasons.append(f"{name} outside workspace and tools: {value}")
                    elif "url" in key.lower():
                        reasons.append(f"web request: {name}")
        elif kind == "user":
            msg = event.get("message") or {}
            for block in msg.get("content") or []:
                if not isinstance(block, dict) or block.get("type") != "tool_result":
                    continue
                call_id = block.get("tool_use_id")
                is_error = bool(block.get("is_error"))
                name, params = calls.get(call_id, ("", {}))
                if name in ("powershell", "bash") and call_id not in denied_ids:
                    shell_ran.add(call_id)
                content = block.get("content")
                if not is_error and call_id in pending_views:
                    views.append(pending_views.pop(call_id))
                elif not is_error:
                    # Any other picture the model was shown, whatever its file type.
                    unattributed += any(isinstance(part, dict) and part.get("type") == "image"
                                        for part in (content if isinstance(content, list) else []))
                else:
                    pending_views.pop(call_id, None)
                    if name in ("powershell", "bash") and call_id not in denied_ids:
                        text = result_text(content)
                        refusal = DENIED.search(text)
                        if refusal:
                            line = text[text.rfind("\n", 0, refusal.start()) + 1:].split("\n", 1)[0].strip()[:240]
                            command = next((v for k, v in fields(params) if k.lower() in COMMAND_KEYS), "")
                            refusals[call_id or ("line", index)] = (line, command)
        elif kind == "result":
            if isinstance(event.get("usage"), dict):
                usage = event["usage"]
            if isinstance(event.get("modelUsage"), dict):
                model_usage = event["modelUsage"]
            for entry in event.get("permission_denials") or []:
                if isinstance(entry, dict):
                    if entry.get("tool_use_id") in denied_ids:
                        continue  # Already recorded with its reason.
                    tool = entry.get("tool_name") or "tool"
                    denials.append(f"provider denied {tool}")
                    if entry.get("tool_use_id"):
                        denied_ids.add(entry["tool_use_id"])
                else:
                    denials.append("provider reported denied actions")
            completed = event.get("subtype") == "success" and event.get("is_error") is False
            if not completed:
                errors = event.get("errors")
                detail = (event.get("error")
                          or ("; ".join(map(str, errors)) if isinstance(errors, list) and errors else None)
                          or (event.get("result") if event.get("is_error") and event.get("result") else None)
                          or event.get("subtype")
                          or "provider error without a message")
                failure = reported = str(detail)
        elif kind == "error":
            failure = reported = str(event.get("error") or event.get("message")
                                     or "provider error without a message")

    for call_id, (line, command) in refusals.items():
        if call_id not in denied_ids:
            for_review["refusal", line, command] = dict(refusal=line, command=command)
    if completed and not seen_init:
        reasons.append(f"missing {sitter.capitalize()} initialization event")

    if hook_log is None and env:
        home = next((v for k, v in env.items() if k.upper() == "HOME"), None)
        if home:
            candidate = Path(home) / hosts.CLAUDE_PRIVATE / "hook.jsonl"
            if candidate.is_file():
                hook_log = candidate
    observed_effort, hooked = None, set()
    if hook_log is not None and Path(hook_log).is_file():
        for h_index, h_line in enumerate(Path(hook_log).read_text(encoding="utf8").splitlines(), 1):
            if not h_line.strip():
                continue
            try:
                rec = json.loads(h_line)
                if not isinstance(rec, dict):
                    raise ValueError("hook record is not an object")
            except ValueError:
                reasons.append(f"unreadable hook record {h_index}")
                continue
            level = rec.get("effort")
            if level is not None:
                observed_effort = level
            if level != EFFORTS[sitter]:
                reasons.append(f"unexpected effort {level}, expected {EFFORTS[sitter]}")
            rec_model = rec.get("model")
            if rec_model is not None and rec_model != MODELS[sitter]:
                reasons.append(f"unexpected model {rec_model}, expected {MODELS[sitter]}")
            rec_mode = rec.get("permission_mode")
            if rec_mode is not None and rec_mode != "dontAsk":
                reasons.append(f"{sitter.capitalize()} hook saw unexpected permission mode {rec_mode}")
            hooked.add(rec.get("tool_use_id"))
    # Only the hook puts a shell call in the sandbox. One that ran without it was not confined.
    unhooked = len(shell_ran - denied_ids - hooked) if hook_log is not None else 0
    if unhooked:
        reasons.append(f"{unhooked} shell call{'s' * (unhooked > 1)} ran without a hook record")

    if completed and reported:
        for_review["provider", reported] = dict(provider_error=reported)
    if not completed and not failure:
        failure = "no terminal success event"
    partial = not usage and bool(messages)
    if partial:
        # A message's own output count is an early value: in recorded sittings the input and
        # cache sums equalled the final usage and the output sum was a fraction of it.
        totals = Counter()
        for data in messages.values():
            for k, v in data.items():
                if whole(v) and k != "output_tokens":
                    totals[k] += v
        usage = dict(totals)
    reported_usage = dict(usage)
    if model_usage is not None:
        reported_usage["modelUsage"] = model_usage
        others = sorted(set(model_usage) - {MODELS[sitter]})
        if others:
            # A helper model inside the program is not the sitter changing. A person decides.
            for_review["models", *others] = dict(other_models=others)
    return dict(tokens=tokens(usage, sitter), reported_usage=reported_usage, tokens_partial=partial,
                actions_seen=actions, denials=list(dict.fromkeys(denials)),
                for_review=list(for_review.values()),
                unattributed_views=unattributed,
                model_reported=observed_model, effort_reported=observed_effort,
                views=views, completed=completed,
                failure=failure if not completed else None, provider_error=reported,
                audit=list(dict.fromkeys(reasons)))


def parse(stream, work, host, sitter, env=None, hook_log=None):
    if PROGRAMS[sitter] == "claude":
        return parse_claude(stream, work, host, sitter, env, hook_log)
    usage, reasons, views, denials = {}, [], [], []
    for_review = {}  # The same command can appear in both start and completion events.
    steps = {}
    unattributed_views = 0
    completed, failure, observed_model = False, None, None
    reported = None  # The provider's own last error, even if the sitting went on.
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
                failure = reported = str(result.get("error") or result.get("status"))
        if kind in ("turn.failed", "error"):
            failure = reported = str(event.get("error") or event.get("message")
                                     or "provider error without a message")
        if kind == "init":
            init = event.get("init") or {}
            observed_model = init.get("model")
            if init.get("permission_mode") != "proceed-in-sandbox":
                reasons.append(f"{sitter.capitalize()} did not confirm proceed-in-sandbox")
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
            error = str(info.get("error") or "")
            output = (info.get("output") or "") if name == "run_command" else ""
            success = step.get("state") == "DONE" and not info.get("error")
        elif kind in ("item.started", "item.updated", "item.completed"):
            item = event["item"]
            name = item.get("type", "")
            if name == "tool_call":
                name = item.get("tool", "")
            params = item
            error = str(item.get("error") or "")
            failed = item.get("exit_code") or item.get("status") == "failed"
            output = (item.get("aggregated_output") or "") if failed else ""
            success = kind == "item.completed" and item.get("status", "completed") == "completed"
        else:
            continue
        name = name.lower()
        if not name or name in ("agent_message", "reasoning", "todo_list", "plan_update"):
            continue
        actions += 1
        if DENIED.search(error):
            denials.append(f"{name} refused: {error.strip()[:240]}")
        refusal = DENIED.search(output)
        if refusal:
            # A sitter's own script prints these words too. PowerShell files a type that
            # its language mode does not allow under PermissionDenied. Only a person can
            # tell whether the sandbox stopped the supplied tool.
            line = output[output.rfind("\n", 0, refusal.start()) + 1:].split("\n", 1)[0].strip()[:240]
            command = next((v for k, v in fields(params) if k.lower() in COMMAND_KEYS), "")
            for_review["refusal", line, command] = dict(refusal=line, command=command)
        if re.search(EXTERNAL_TOOL, name):
            reasons.append(f"external tool: {name}")
        opened = False
        for key, value in fields(params):
            if key.lower() in COMMAND_KEYS:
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
    if PROGRAMS[sitter] == "agy" and completed and not observed_model:
        reasons.append(f"missing {sitter.capitalize()} model and sandbox initialization event")
    if completed and reported:
        # The sitting went on. Its seconds still include the provider's delay.
        for_review["provider", reported] = dict(provider_error=reported)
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
                failure=failure if not completed else None, provider_error=reported,
                audit=list(dict.fromkeys(reasons)))


REQUESTED = "requested.png"


def metrics(log, views, budget, work=None):
    calls, sheets, breaches, withheld = [], [], [], []
    for entry in sorted(log.glob("*.json")):
        record = json.loads(entry.read_text(encoding="utf8"))
        if record.get("withheld"):
            # No engine started, so this is no engine call: it has no run, sheet or memory.
            withheld.append(record["action"])
            continue
        calls.append(record)
        if record["action"] == "sheet" and record["ok"]:
            viewed = True if record.get("path") in views else None
            sheets.append(dict(path=record.get("path"), copy=record.get("copy"), viewed=viewed))
        if record["action"] in WITHHELD:
            # A wrapper before version 2 ran the call.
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
                withheld=withheld, requested_views=requested, engine_calls=calls)
