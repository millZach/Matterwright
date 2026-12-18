# Stage 1 trial runner

From the repository root, install the [grader dependencies](../README.md#grading-a-delivery)
and the [wheel build tools](../../crates/mw-py/README.md#build-and-try). Use CPython
3.11 or newer, a clean engine checkout and a private, short output path outside all
repositories. Sign in beforehand. Both languages require the native Codex CLI for
sandboxed rebuilds. Neon also needs agy with terminal sandbox support.

```text
python -m eval.trials prepare --out <folder>
python -m eval.trials run --out <folder> --task eval/dev/measured-locator --language commands --sitter neon --seconds 120
python -m eval.trials run --out <folder> --task eval/dev/measured-choir-steps eval/dev/invented-hushmark --sitter astra neon --condition measurements images --language pair --seed 7 --repeats 3
python -m eval.trials summary --out <folder>
python -m unittest discover -s eval/trials
```

## Protocol

- Prepare builds locked release `mw` and a maturin wheel, installs the wheel in a clean
  venv and captures each engine guide plus shared conventions. On Windows it copies the
  installed CPython runtime without site packages. Use a fresh folder for each build.
- Defaults are one pair starting at `--repeat 1`, seed 1, measurements only and
  600 seconds per phase. The repeat number, assignment name, sitter, condition and seed
  determine the language order. One loopback port (48237, never listening) locks the
  machine. A duplicate trial directory stops the run. No automatic retries.
- The first workspace contains only the guide, assignment and named sibling mesh inputs
  (simple file names ending in OBJ, STL, PLY or GLB). The prompt includes the same guide.
  A final answer ends a session. The wall limit terminates the process tree.
  Archive before adding the revision request. Keep the working source, GLB and project.
- Each phase gets an empty home and a minimal environment. Codex uses an ephemeral
  workspace-write session, a temporary copy of its file login, disabled network,
  web search, personal config, rules, project instructions, apps, hooks and plugins.
  Windows requires MXC. Neon uses a fresh embedded server, OS sign-in, disabled slash
  expansion, accept-edits with proceed-in-sandbox and denied URL and MCP access.
  Neither uses a resume flag. Built-in tools, system policies and runtime directories
  can still exist. Run only on hosts supporting the requested sandboxes.
- A breach invalidates the trial and stops further phases. Review the JSONL and stderr.
  The audit checks visible shell commands, file arguments and external tools. It can
  misread quoting or miss computed paths, script internals, implicit reads and hidden
  tool activity. The sandboxes permit some reads beyond the workspace. Keep logs private.
- The command launcher and Python request hooks count completed engine runs, failures
  and saved sheets, including overwrites. Measurements are unlimited. Images permits
  one blockout and one final sheet. Measurements permits none. A reported image open
  is evidence of access only. Unknown views stay null. Raw requests, interactive review
  and servers are outside the protocol. Instrumentation in the workspace is auditable
  but not tamper-proof. Bypassing a launcher or killing a process can lose observations.
- Rebuilds start with just the source and original mesh inputs in a clean Codex sandbox,
  with a separate budget equal to the phase limit. Commands import inputs in scene units,
  run the script and export its revision. Python runs the submitted file. Both deliveries
  and rebuilds use the same archived first GLB for preservation checks.

## Reading results

`trials/<assignment>.<sitter>.<condition>.<repeat>.<language>/trial.json` links results
by phase. Each phase has its prompt, events, diagnostics, submitted artifacts,
engine observations, rebuild and both grader reports. Compare pass status separately
from byte identity. A changed revision ID can change the GLB without changing geometry.

The tab-separated summary gives counts and mean[min..max] by task and group.
Verified phases finished in time and passed both grades. Costs divide all recorded
phase time or tokens by verified phases. No money conversion. Each group with several
tasks also drops the task with the highest pooled verification rate for that sitter,
phase and condition (alphabetical tie break). Invalid trials appear separately.
NA means incomplete data or no verified denominator. Provider token definitions
differ. Never add cached or reasoning fields to totals. The runner reports the
maximum observed single engine process peak in bytes (Python includes its host),
not combined helper memory. Startup and edit latency cannot be separated here.
