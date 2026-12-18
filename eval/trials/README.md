# Stage 1 trial runner

From the repository root, install the [grader dependencies](../README.md#grading-a-delivery)
and the [wheel build tools](../../crates/mw-py/README.md#build-and-try). Use CPython
3.11 or newer, a clean engine checkout and a private, short output path outside all
repositories. The path may not contain white space. Sign in beforehand. Both
languages require the native Codex CLI for sandboxed rebuilds. The `agy` sitters
(`neon` and `opus`) also need `agy` with terminal sandbox support.

```text
python -m eval.trials prepare --out <folder>
python -m eval.trials run --out <folder> --task eval/dev/measured-locator --language commands --sitter neon --seconds 120
python -m eval.trials run --out <folder> --task eval/dev/measured-choir-steps eval/dev/invented-hushmark --sitter astra neon opus --condition measurements images --language pair --seed 7 --repeats 3
python -m eval.trials summary --out <folder>
python -m eval.trials invalidate --out <folder> --trial <name> --reason "<text>"
python -m unittest discover -s eval/trials
```

## Protocol

- Sitters: `astra` (`gpt-6.3-astra` via Codex at `xhigh`), `neon` (`gemini-4-neon-xhigh` via `agy` at `xhigh`) and `opus` (`claude-opus-5-5-high` via `agy` at `high`, the top effort setting `agy` offers for it). Compare results between interfaces within one sitter, never between sitters.
- Prepare builds locked release `mw` and a maturin wheel, installs the wheel in a clean venv and captures each engine guide plus shared conventions. On Windows it copies the installed CPython runtime without site packages. Use a fresh folder for each build.
- Defaults are one pair starting at `--repeat 1`, seed 1, measurements only and 600 seconds per phase. The repeat number, assignment name, sitter, feedback condition and seed determine language order. A loopback port (48237, never listening) locks the machine. A duplicate trial directory stops the run. There are no automatic retries.
- The first workspace contains the guide, assignment and named sibling mesh inputs (simple file names ending in OBJ, STL, PLY or GLB). The prompt includes the guide. A final answer ends the sitting. At the limit the runner stops the Windows job or POSIX process group. A POSIX descendant that starts a new session can escape the group.
- A missing or empty first GLB skips the revision sitting and counts as a revision failure, even if a clean build succeeds. Otherwise the runner archives the first delivery before adding the revision request. It retains source, the GLB and working files. It removes PNGs at every depth and rejects provider folders and instruction files.
- The command launcher and Python request hooks count completed engine runs, failures and saved sheets, including overwrites. A path file in the kit's site packages loads the Python hooks, and prepare stops unless they load beside another `sitecustomize` on `PYTHONPATH`. The trial launcher accepts both `--to path` and `--to=path` for sheets. Both conditions allow unlimited measurements. With images, use at most one blockout and one final review sheet. Measurements alone permits no review sheets. In either condition the sitter can use the sheet operation once more to deliver an explicitly requested view as `requested.png` at the workspace root. In measurements it must never open an image. Even a view-only edit must deliver `revised.glb`.
- Rebuilds start with just the source and original mesh inputs in a clean Codex sandbox, with a separate budget equal to the phase limit. Commands import inputs in scene units, run the script and export its revision. Python runs the submitted file. Both revision grades compare against the same archived first GLB.
- Each grading call also has the phase limit as its own budget. A grade that reaches it is a runner failure and ends that trial alone. The delivered files stay in the trial folder for a later grade.

## Isolation and event evidence

The sitting and each rebuild work in separate `<out>/<random>/sandbox/work` folders. The two nearest parents hold no results. Three levels up is the output root. The sandboxes can allow other reads, including through absolute paths. Each sitting gets a fresh home and a minimal environment. Run only on machines supporting the requested sandboxes. Keep event files private.

| Program | Isolation and evidence from this project's probes |
| --- | --- |
| Codex | Ephemeral workspace-write sitting with a temporary file login, disabled network and web search, no personal config, rules, project instructions, apps, hooks or plugins. Windows requires MXC. JSONL includes shell commands, output and exit codes, changed paths, tool names and final usage. It did not echo the pinned model or sandbox mode or list denied actions separately. A completed `view_image` had no path. The runner records that open without attributing it to a particular sheet. |
| agy | Fresh embedded server, OS sign-in, no slash expansion, accept-edits with proceed-in-sandbox, URL and MCP denies. The initial event confirms the model and permission mode. Steps show tool parameters, command text, some output, tool errors and usage. The result can report denied actions even on success. A successful `read_file` for a PNG identifies its path. A path used for multiple sheets leaves each view unknown. On Windows its terminal ran PowerShell in constrained language mode and put its own `sitecustomize` first on `PYTHONPATH`. |

The audit permits the workspace, active tools, runtime and fresh home (including agy's long-output files, excluding `.codex`). An explicit outside file argument or URI in a tool call is a breach even if the file is missing. Codex shows a Windows command as quoted arguments with doubled backslashes, and the audit undoes that quoting first. Words end at white space, quotes, a backtick and `; | & < > ( ) { } ,`. The audit reads every word. A quoted text also counts as one path when it names something outside that exists. It expands the sitting's environment and treats `$PWD` as the workspace. Web and network commands, existing outside targets, upward escapes, outside home, profile, temporary, program data and credential locations and unresolved protected variables are breaches. A breach can reflect an attempt even when no read succeeded.

Bare roots (`ls /`), share-shaped text (`\\server\share\file`), drive-relative names on assigned drives (`D:file`) and a tilde directly before a name (`~guest`, `~guest/notes`, `~5`, `~x/2`) go to review without a filesystem lookup. These can be real reads, separators, escapes or expressions. Unknown variables with path suffixes, missing outside paths and ordinary Windows drive paths on POSIX also need review. A file can disappear before the audit. Each finding stays in the phase's `for_review` list with its command. The sitting continues and the trial remains eligible.

Recognized code escapes, switches, repeated separators alone, standard stream devices and labels resembling unassigned drives are ignored. A numeric path such as `/2` or `//2` is ignored only if absent on the workspace drive. Quoting and ambiguous operands can still cause false alarms or hide access.

Known gaps: the audit does not follow `cd`, so it reads a relative path after `cd ~` against the workspace. It does not see a path built from pieces (`${x}..`, `${PWD%work}`, `a.txt+..\b.txt`) or attached to a short option (`-C/etc`). A system variable that names an existing place ends the trial even in `echo $env:SystemRoot`.

Neither program gives a complete trace of reads, computed paths, actions inside scripts or hidden tools. An image open cannot establish perception. Built-in tools and system policies can still exist. Bypassing instrumentation or killing a process can lose observations. Raw requests, interactive review and servers are outside the protocol.

## Reading results

`trials/<assignment>.<sitter>.<condition>.<repeat>.<language>/trial.json` records the phases. Each sitting has a prompt, events, diagnostics, available delivered files, engine observations and both grader reports. Compare verdicts separately from byte identity. A revision ID can change without changing geometry.

Before accepting the results, the lead reads every entry under `FOR REVIEW` in the summary. Each gives the trial directory name, phase and the path or refusal line with its command, or a provider error. Check the original events. For a confirmed breach, run `invalidate` with that directory name and a reason, then rerun `summary`. This records the breach and UTC time, marks the trial invalid and preserves the phase evidence. Findings remain visible even on invalid trials.

A breach stops the trial. Provider and runner failures also invalidate a trial and appear separately from breaches. Check failures after tool activity for sitter-induced causes such as excessive output. A provider error followed by the time limit is a provider failure. The time limit alone is a failed phase of an eligible trial. A provider error in a sitting that still finished goes to review, because the sitting's seconds include the delay.

A provider's denial report and a refusal in a tool's error field are provider failures. Refusal words in a command's own output go to review with the first such line and the command, because a sitter's script can print them. PowerShell reports a type that constrained language mode does not allow as `PermissionDenied`. Invalidate the trial if the sandbox stopped the supplied tool. Codex output is read only for a failed command, so a refusal inside a command that exits with zero stays unseen. The lead reruns an invalid trial under a new repeat number. Invalid trials are excluded from the tab-separated tables.

The summary gives counts and mean[min..max] by task and group. Verified phases finished in time and passed both grades. Skipped phases count under `not_run` and failures and contribute no measurements. A second group row removes the task with the highest pooled verification rate for that sitter, phase and condition (alphabetical tie break) when several tasks exist.

| Provider | Input not read from cache (`input_uncached`) | Input read from cache (`input_cached`) |
| --- | --- | --- |
| Codex | `input_tokens - cached_input_tokens` | `cached_input_tokens` |
| agy | `input_tokens` | `cache_read_tokens` |

For `opus` (measured in this project's `agy` probes with `claude-opus-5-5-high`), `input` and `input_uncached` come from `input_tokens` (uncached input tokens for each step, excluding `cache_read_tokens`, with no separate cache-write field reported by `agy`), `cached` and `input_cached` come from `cache_read_tokens` (input read from cache), `output` comes from `output_tokens`, `reasoning` comes from `thinking_tokens` (reported as `0` on every probed step), `images` is missing (`NA` in the summary) because `agy` reported no image-token field, and `total` comes from `total_tokens` (which equaled `input_tokens + output_tokens`, excluding `cache_read_tokens`). Final `result` usage equaled the sum of completed `step_update` usages across steps.

Keep the raw usage fields. Do not add reasoning or cached tokens to reported totals. Codex supplied usage only on completion. Without final usage, the runner sums agy's last completed update per step and marks the counts partial. Each spread includes available values. An incomplete cell gives the counts of missing and partial values among sittings that ran.

Each `/verified` cell divides the sum of available sitting seconds, uncached input tokens, cached input tokens or output tokens respectively by the number of verified phases in that row. The numerator includes failed sittings and partial values. Missing values are omitted, so incomplete costs can understate usage. NA means no available values or no verified denominator for a cost. There is no money conversion. Peak bytes are the maximum observed single engine process working set, including the Python host where applicable. Separate helper memory, startup and routine edit latency remain unmeasured.
