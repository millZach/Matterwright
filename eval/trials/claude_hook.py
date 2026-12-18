"""PreToolUse hook: deny background calls and route shell commands through claude_shell.py."""

import base64
import json
from pathlib import Path
import shlex
import sys


def ps_quote(text):
    return "'" + str(text).replace("'", "''") + "'"


def main():
    if len(sys.argv) not in (3, 4):
        raise ValueError("expected config path and record path")
    config = Path(sys.argv[1])
    record_path = Path(sys.argv[2])
    shell = Path(sys.argv[3]) if len(sys.argv) == 4 else Path(__file__).resolve().with_name("claude_shell.py")

    # Claude Code writes UTF-8. Text mode would read it in the system's code page.
    data = json.load(sys.stdin.buffer)
    if not isinstance(data, dict):
        raise ValueError("hook input must be a JSON object")
    tool_name = data.get("tool_name")
    if tool_name not in ("PowerShell", "Bash"):
        raise ValueError(f"unexpected tool: {tool_name}")
    tool_input = data.get("tool_input")
    if not isinstance(tool_input, dict):
        raise ValueError("missing tool_input")
    command = tool_input.get("command")
    if not isinstance(command, str):
        raise ValueError("missing command")

    effort = data.get("effort")
    level = effort.get("level") if isinstance(effort, dict) else None
    entry = dict(model=data.get("model"), effort=level, permission_mode=data.get("permission_mode"),
                 tool_use_id=data.get("tool_use_id"))
    with record_path.open("a", encoding="utf8") as log:
        log.write(json.dumps(entry) + "\n")

    if tool_input.get("run_in_background"):
        response = dict(hookSpecificOutput=dict(
            hookEventName="PreToolUse",
            permissionDecision="deny",
            permissionDecisionReason="background commands are not allowed in this session",
        ))
    else:
        updated = dict(tool_input)
        encoded = base64.b64encode(command.encode("utf8")).decode("ascii")
        if tool_name == "PowerShell":
            updated["command"] = (
                f"& {ps_quote(sys.executable)} -IS {ps_quote(shell)} {ps_quote(config)} "
                f"'{encoded}'; exit $LASTEXITCODE"
            )
        else:
            updated["command"] = "exec " + shlex.join([
                sys.executable, "-IS", str(shell), str(config), encoded,
            ])
        response = dict(hookSpecificOutput=dict(
            hookEventName="PreToolUse",
            permissionDecision="allow",
            permissionDecisionReason="runs in the sandbox",
            updatedInput=updated,
        ))
    output = json.dumps(response)
    print(output)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # Print nothing to stdout on error so Claude Code refuses the shell call.
        sys.exit(1)
