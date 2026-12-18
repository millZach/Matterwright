"""Offline runner tests, including real subprocesses and the independent grader."""

from contextlib import redirect_stdout
from datetime import datetime, timezone
import io
import json
import os
from pathlib import Path
import sys
import time
import unittest
from unittest import mock

from eval.trials import events, hosts, runner, summary
from eval.trials.__main__ import main, outside_repo

sys.path.insert(0, str(hosts.HERE.parent / "tools"))
from test_grade import box, check, checks, scene
sys.path.pop(0)


class Trials(unittest.TestCase):
    def setUp(self):
        self.out = self.enterContext(hosts.scratch()).resolve()
        self.work = self.out / "work"
        self.work.mkdir()
        self.host = self.out / "tools" / "python"
        self.host.mkdir(parents=True)
        self.events = self.out / "events.jsonl"

    def read(self, *records, sitter="astra", env=None):
        self.events.write_text("".join(json.dumps(e) + "\n" for e in records))
        return dict(timeout=False, **events.read_events(self.events, self.work, self.host, sitter, env))

    def test_audits_invocations_but_not_output_or_prose(self):
        def call(**item):
            return dict(type="item.completed", item=item)

        cmd = (r'"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe" '
               r'-Command "Get-Content .\\brief.md; echo \"test\"; print(len(edges)//2)"')
        self.assertEqual(self.read(
            call(type="command_execution", command=cmd, aggregated_output="https://example.org"),
            call(type="agent_message", text="cat ../notes"),
            call(type="file_change", changes=[dict(path=str(self.work / "source"))]),
        )["audit"], [])
        (self.out / "work-lookalike").mkdir()
        (self.out / "work-lookalike/data").touch()
        for bad in ("cat ../notes", "Get-Content ..\\secret", f"ls {self.out}", "dir C:\\Temp",
                    "cat ~/.profile", "curl https://example.org", "cd ..", "cat $HOME/test",
                    f"cat {self.host}/../private", f"cat {self.work}-lookalike/data"):
            with self.subTest(command=bad):
                self.assertTrue(self.read(call(type="command_execution", command=bad))["audit"])
        self.assertTrue(self.read(call(type="web_search", query="test"))["audit"])
        self.assertTrue(self.read(call(type="file_change", changes=[dict(path="../x")]))["audit"])

    def test_neon_events_and_missing_tokens(self):
        def step(name, **params):
            return dict(event="step_update", step_update=dict(
                tool_name=name, state="DONE", tool_info=dict(name=name, parameters=params)))
        data = self.read(dict(event="init", init=dict(model=hosts.MODELS["neon"],
                                                      permission_mode="proceed-in-sandbox")),
                         step("view_file", AbsolutePath=str(self.work / "final.png")),
                         step("run_command", CommandLine="cat ../notes"),
                         step("view_file", AbsolutePath=str(self.out / "private")),
                         step("read_url_content", Url="https://example.org"),
                         dict(event="result", result=dict(status="SUCCESS", usage=dict(
                             input_tokens=10, cache_read_tokens=0, thinking_tokens=3))),
                         sitter="neon")
        self.assertTrue(data["completed"])
        self.assertEqual(data["tokens"]["reasoning"], 3)
        self.assertEqual(data["tokens"]["cached"], 0)
        self.assertIsNone(data["tokens"]["images"])
        self.assertEqual(data["views"], [str(self.work / "final.png")])
        self.assertIn("command outside workspace, tools and fresh home: ../notes", data["audit"])
        self.assertIn(f"view_file outside workspace and tools: {self.out / 'private'}", data["audit"])
        self.assertIn("external tool: read_url_content", data["audit"])

    def test_wrong_model(self):
        data = self.read(dict(event="init", init=dict(model="wrong",
                         permission_mode="proceed-in-sandbox")), sitter="neon")
        self.assertEqual(data["audit"], [f"unexpected model wrong, expected {hosts.MODELS['neon']}"])

    def test_missing_sandbox(self):
        data = self.read(dict(event="init", init=dict(model=hosts.MODELS["neon"])), sitter="neon")
        self.assertEqual(data["audit"], ["Neon did not confirm proceed-in-sandbox"])

    def test_sandbox_denial_despite_success_envelope(self):
        init = dict(event="init", init=dict(model=hosts.MODELS["neon"],
                                            permission_mode="proceed-in-sandbox"))
        tool = dict(event="step_update", step_update=dict(
            tool_name="run_command", state="DONE", tool_info=dict(
                parameters=dict(CommandLine="mw ops"), output="Access is denied.\r\n")))
        end = dict(event="result", result=dict(status="SUCCESS", denied_actions=[dict(action="command")]))
        data = self.read(init, tool, end, sitter="neon")
        self.assertTrue(data["completed"])
        self.assertIn("run_command refused: Access is denied.", data["denials"])
        self.assertIn("provider reported denied actions", data["denials"])
        self.assertEqual(data["audit"], [])
        for text in ("Permission denied", "Blocked by sandbox", "Operation not permitted"):
            with self.subTest(text=text):
                blocked = dict(type="item.completed", item=dict(
                    type="command_execution", exit_code=1, aggregated_output=text))
                self.assertEqual(self.read(blocked)["denials"], ["command_execution refused: " + text])
        tool["step_update"]["tool_info"] = dict(error=dict(message="permission check failed"))
        self.assertTrue(self.read(tool, sitter="neon")["denials"])

    def test_fresh_profiles_and_explicit_model_selection(self):
        with mock.patch.object(hosts, "program", side_effect=lambda name: name):
            for sitter in hosts.MODELS:
                args = hosts.command(sitter, self.work, self.host, "model")
                self.assertEqual(args[args.index("--model")+1], hosts.MODELS[sitter])
                self.assertIn("--sandbox", args)
                if sitter == "astra":
                    self.assertIn("--ignore-user-config", args)
                    self.assertIn("--ephemeral", args)
                    self.assertIn("--ignore-rules", args)
                    self.assertEqual(args[args.index("--sandbox")+1], "workspace-write")
                    self.assertIn("model_reasoning_effort=xhigh", args)
                else:
                    self.assertIn("--no-server", args)
                    self.assertIn("xhigh", args)
                    settings = json.loads(args[args.index("--settings")+1])
                    self.assertIs(settings["allowNonWorkspaceAccess"], False)
                    self.assertEqual(settings["toolPermission"], "proceed-in-sandbox")
                    self.assertIn("read_url(*)", settings["permissions"]["deny"])

    def test_counts_repeated_sheets_and_failed_runs(self):
        for i, action in enumerate(["run", "sheet", "sheet", "sheet", "run"]):
            (self.work / f"{i}.json").write_text(json.dumps(dict(
                action=action, ok=i != 0, peak_bytes=i + 1, path="same.png")))
        for budget in (0, 2):
            data = events.metrics(self.work, ["same.png"], budget)
            self.assertEqual(data["sheet_count"], 3)
            self.assertEqual([s["viewed"] for s in data["sheets"]], [None, None, None])
            self.assertIn("exceed", data["breaches"][0])
            self.assertEqual((data["runs"], data["failed_runs"], data["peak_bytes"]), (2, 1, 5))
        (self.work / "2.json").unlink()
        self.assertFalse(events.metrics(self.work, [], 2)["breaches"])

    def test_wall_limit_and_immediate_grandchild(self):
        started, escaped = self.out / "started", self.out / "escaped"
        child = ("import time; from pathlib import Path; "
                 f"Path({str(started)!r}).touch(); time.sleep(1.5); Path({str(escaped)!r}).touch()")
        parent = ("import subprocess,sys,time; "
                  f"subprocess.Popen([sys.executable, '-c', {child!r}]); time.sleep(5)")
        with mock.patch.object(hosts.subprocess, "Popen", wraps=hosts.subprocess.Popen) as popen:
            result = hosts.launch([sys.executable, "-c", parent],
                                  self.work, os.environ, 1.25, self.events, self.out / "err")
        if hosts.WINDOWS:
            self.assertTrue(popen.call_args.kwargs["creationflags"] & 0x4)
        self.assertTrue(started.exists())
        self.assertTrue(result["timeout"])
        self.assertLess(result["seconds"], 5)
        time.sleep(1.6)
        self.assertFalse(escaped.exists())

    def test_no_home_or_path_leak(self):
        with mock.patch.dict(os.environ, PERSONAL_SECRET="secret"):
            with hosts.environment(self.work, self.host) as env:
                self.assertNotIn("PERSONAL_SECRET", env)
                self.assertNotEqual(env["HOME"], str(Path.home()))
                self.assertNotIn(str(hosts.ROOT), env["PATH"])
                self.assertEqual(list(self.work.iterdir()), [])
        self.assertFalse(Path(env["HOME"]).exists())
        (self.out / ".git").touch()
        with self.assertRaisesRegex(ValueError, "outside"):
            outside_repo(self.work / "results")

    def test_pairs_and_repeats(self):
        def order(seed):
            return [s for _, s in runner.schedule([self.work], ["astra"], ["images"],
                                                   "pair", 2, 4, seed)]
        self.assertEqual(order(4), order(4))
        self.assertNotEqual([s["language"] for s in order(4)], [s["language"] for s in order(7)])
        for i in range(0, 8, 2):
            first, second = order(4)[i:i+2]
            self.assertEqual(first["repeat"], second["repeat"])
            self.assertEqual(first["repeat"], 2 + i//2)
            self.assertNotEqual(first["language"], second["language"])

    def test_ordinary_shell_and_python(self):
        with hosts.environment(self.work, self.host) as env:
            for cmd in (r"'\n'", r"r'\s+'", "(a+b)/c", "a /2", "cmd.exe /c dir", "dir /b",
                        "cat sub/../brief.md", "echo $env:TEMP", "ls $env:TEMP/brief.md",
                        "index={v:i for i,v in seq}", "cat $TMPDIR/brief.md"):
                with self.subTest(cmd=cmd):
                    self.assertEqual(list(events.audit_command(cmd, self.work, self.host, env)), [])

    def test_code_and_switches_do_not_end_a_trial(self):
        commands = (
            r"(Get-Content model.mw -Raw) -split '\r?\n' | Select-Object -First 5",
            r"Get-Content .\model.mw | Select-String -Pattern '^\s*part '",
            r'''python -c "import re; print(re.split(r'[/\\]', 'a/b'))"''',
            'python -c "print(total /count)"',
            '''python -c "... print(d['a']/d['b'], (d['a']+1)/2)"''',
            r'''python -c "print('a\tb'); print('50%/50%')"''',
            '''python -c "s='<b>x</b>'; print(s)"''',
            "findstr /n /i sheet guide.md",
            r"... | ForEach-Object { $_ -replace '\\','/' }",
            r"python - <<'PY'\nimport math\nprint(math.pi)\nPY",
        )
        for command in commands:
            with self.subTest(command=command):
                item = dict(type="command_execution", command=command)
                data = self.read(dict(type="item.completed", item=item))
                self.assertEqual(data["audit"], [])
                for finding in data["for_review"]:
                    self.assertEqual(finding["command"], command)

    def test_outside_reads_still_breach(self):
        outside = self.out / "elsewhere" / "data"
        outside.parent.mkdir()
        outside.touch()
        with hosts.environment(self.work, self.host) as env:
            for command in (r"Get-Content ..\..\..\trials\x\initial\grade.json",
                            "Get-ChildItem ..", r"Get-ChildItem C:\Users", "cat ~/.codex/auth.json",
                            r"Get-Content $env:USERPROFILE\.codex\auth.json", "curl https://example.com",
                            "cd ..; ls", f'type "{outside}"', r"dir \\server\share\gone",
                            "wget missing", r"type C:\ProgramData\gone", r"type C:\Temp\gone",
                            r"type C:\Windows\Temp\gone", "cat /var/tmp/gone",
                            r"type C:\Users\other\gone", "cat /home/other/gone", "cat /tmp/gone",
                            "cat /somewhere/.codex/auth.json", "cat file://server/share/gone"):
                with self.subTest(command=command):
                    item = dict(type="command_execution", command=command)
                    data = self.read(dict(type="item.completed", item=item), env=env)
                    self.assertTrue(data["audit"])
                    self.assertFalse(data["for_review"])

    def test_missing_command_path_and_strict_tool_paths(self):
        # Use a neutral absolute name. The test scratch area itself is under a protected
        # profile or temporary directory, and creating files at the drive root needs privileges.
        target = Path(self.work.anchor) / self.out.name / "gone file"
        value = str(target)
        command = f'type "{value}"'
        item = dict(type="command_execution", command=command)
        started = dict(type="item.started", item=item)
        done = dict(type="item.completed", item=item)
        data = self.read(started, done)
        self.assertEqual(data["audit"], [])
        self.assertEqual(data["for_review"], [dict(path=value, command=command)])
        with mock.patch.object(Path, "exists", autospec=True, return_value=True) as exists:
            data = self.read(done)
            exists.assert_called_with(target)
        self.assertEqual(data["audit"], ["command outside workspace, tools and fresh home: " + value])
        self.assertEqual(data["for_review"], [])
        for key, text in (("path", value), ("file", value), ("uri", target.as_uri())):
            with self.subTest(key=key):
                tool = dict(type="read_file", **{key: text})
                data = self.read(dict(type="item.completed", item=tool))
                self.assertEqual(data["audit"], ["read_file outside workspace and tools: " + text])
                self.assertEqual(data["for_review"], [])

    def test_missing_escape_and_profile_paths_still_breach(self):
        # A neutral parent keeps the upward and variable checks independent of the
        # protected locations used by the system temporary directory.
        root = Path(self.work.anchor) / self.out.name
        env = dict(HOME=str(root / "fresh"), ProgramData=str(root / "data"))
        for command in ("cat ../gone", "cat sub/../../gone", "cat %ProgramData%/gone",
                        "cat ~/.codex/gone", "cat ~other/gone"):
            with self.subTest(command=command):
                self.assertTrue(list(events.audit_command(command, root / "work", self.host, env)))

    def test_outside_path_spellings(self):
        outside = self.out / "private"
        outside.write_text("outside")
        for cmd in ("ls ~", "cat ~user/file", "type D:file", "(cd ..)", "ls ..|head",
                    "ls ${HOME}", "ls $TMPDIR", "ls %HOME%", "ls %LOCALAPPDATA%",
                    "ls %ProgramData%", "cat sub/../../private", "cat $env:TEMP/../private"):
            with self.subTest(cmd=cmd):
                self.assertTrue(list(events.audit_command(cmd, self.work, self.host)))
        if self.work.drive:
            self.assertIsNone(events.local_path(self.work.drive + "file", self.work, self.host, None))
        self.assertTrue(self.read(dict(type="item.completed", item=dict(
            type="file_change", uri=outside.as_uri())))["audit"])
        self.assertTrue(self.read(dict(type="item.completed", item=dict(
            type="file_change", uri="file:///etc/passwd")))["audit"])
        with hosts.environment(self.work, self.host) as env:
            env["ProgramData"] = str(self.out)
            for cmd in ("cat %ProgramData%/private", "cat $TMPDIR/../private",
                        "cat %HOME%/../private", "cat ~/.codex/auth.json"):
                with self.subTest(cmd=cmd):
                    self.assertTrue(list(events.audit_command(cmd, self.work, self.host, env)))

    def test_own_home_and_long_output(self):
        with hosts.environment(self.work, self.host) as env:
            path = Path(env["HOME"]) / ".gemini/antigravity-cli/brain/id/output.txt"
            path.parent.mkdir(parents=True)
            path.write_text("truncated")
            for cmd in ("ls ~", "ls ${HOME}", "ls %HOME%", "cat " + str(path)):
                self.assertFalse(list(events.audit_command(cmd, self.work, self.host, env)))
            for value in (path.as_uri(), str(path)):
                read = dict(event="step_update", step_update=dict(
                    tool_name="read_file", state="DONE", tool_info=dict(parameters=dict(Path=value))))
                self.assertEqual(self.read(read, env=env, sitter="neon")["audit"], [])
                self.assertTrue(self.read(read, sitter="neon")["audit"])

    def test_probe_formats(self):
        path = str(self.work / "requested.png")
        data = self.read(dict(event="step_update", step_update=dict(
            state="DONE", tool_name="read_file", tool_info=dict(parameters=dict(Path=path)))),
            sitter="neon")
        self.assertEqual(data["views"], [path])
        action = dict(type="tool_call", tool="view_image")
        data = self.read(dict(type="item.started", item=action), dict(type="item.completed", item=action))
        self.assertEqual(data["unattributed_views"], 1)
        self.assertEqual(data["views"], [])
        runner.collect(self.work, self.out, data, "model.py", "delivery.glb", 0)
        self.assertIn("opened an image in measurements", data["breaches"])

    def test_usage_and_partial_steps(self):
        usage = dict(input_tokens=82, cached_input_tokens=67, cache_write_input_tokens=0,
                     output_tokens=8, reasoning_output_tokens=2, future_field=123)
        data = self.read(dict(type="turn.completed", usage=usage))
        self.assertEqual(data["reported_usage"], usage)
        self.assertEqual(data["tokens"]["input_uncached"], 15)
        self.assertEqual(data["tokens"]["input_cached"], 67)
        self.assertIsNone(events.tokens({"input_tokens": 7}, "astra")["input_uncached"])
        self.assertIsNone(events.tokens({"input_tokens": 1, "cached_input_tokens": 2},
                                        "astra")["input_uncached"])
        def step(i, count, state="DONE"):
            return dict(event="step_update", step_update=dict(
                step_index=i, state=state, usage=dict(input_tokens=count, cache_read_tokens=50)))
        steps = [step(1, 2), step(1, 4), step(2, 6), step(3, 9, "ACTIVE")]
        data = self.read(*steps, sitter="neon")
        self.assertTrue(data["tokens_partial"])
        self.assertEqual(data["tokens"]["input_uncached"], 10)
        self.assertEqual(data["tokens"]["input_cached"], 100)
        done = dict(event="result", result=dict(status="SUCCESS", usage=dict(
                    input_tokens=12, cache_read_tokens=110, output_tokens=3, total_tokens=15)))
        data = self.read(*steps, done, sitter="neon")
        self.assertFalse(data["tokens_partial"])
        self.assertEqual(data["tokens"]["input_uncached"], 12)
        self.assertEqual(data["tokens"]["input_cached"], 110)

    def test_partial_costs(self):
        def phase(amount, verified=False, partial=False):
            return dict(tokens=dict(input_uncached=amount), tokens_partial=partial, verified=verified,
                        delivery=dict(accepted=True), rebuild=dict(ok=True, grade=dict(accepted=True)),
                        timeout=False, restarts=0, runs=1, failed_runs=0, seconds=5, sheet_count=0,
                        peak_bytes=100)
        row = summary.row([phase(100, True), phase(200, partial=True), phase(None)])
        self.assertEqual(row["input_uncached"], "150.00[100.00..200.00] (missing=1, partial=1)")
        self.assertEqual(row["input_uncached/verified"], "300.00 (missing=1, partial=1)")
        self.assertEqual(row["seconds/verified"], "15.00")

    def test_nested_unmetered_images_and_provider_files(self):
        sub = self.work / "nested/deep"
        sub.mkdir(parents=True)
        (sub / "old.PNG").write_bytes(b"sheet")
        (sub / "notes").touch()
        (sub / "AGENTS.override.md").touch()
        for name in (".agents", ".codex", ".gemini", ".agent"):
            (sub / name).mkdir()
        data = self.read()
        runner.collect(self.work, self.out, data, "model.py", "delivery.glb", 2)
        for name in ("AGENTS.override.md", ".agents", ".codex", ".gemini", ".agent"):
            self.assertIn("forbidden file or folder: " + str((sub / name).relative_to(self.work)),
                          data["breaches"])
        self.assertIn("unmetered image: " + str(Path("nested/deep/old.PNG")), data["breaches"])
        self.assertEqual((self.out / "images/nested/deep/old.PNG").read_bytes(), b"sheet")
        self.assertFalse((sub / "old.PNG").exists())
        self.assertTrue((sub / "notes").exists())

    def test_requested_view_has_own_limit(self):
        log = self.work / ".mw-events"
        log.mkdir()
        for n, name in enumerate(("requested.png", "blockout.png", "draft/final.PNG", "requested.png")):
            path = self.work / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(b"sheet")
            (log / f"{n}.json").write_text(json.dumps(dict(action="sheet", ok=True, path=str(path))))
            if n == 2:
                data = events.metrics(log, [str(path)], 2, self.work)
                self.assertEqual(data["breaches"], [])
                self.assertEqual(data["sheet_count"], 2)
                self.assertEqual(len(data["requested_views"]), 1)
                self.assertTrue(data["sheets"][1]["viewed"])
        self.assertEqual(events.metrics(log, [], 2, self.work)["breaches"],
                         ["more than one requested view"])
        data = self.read()
        runner.collect(self.work, self.out, data, "model.py", "delivery.glb", 2)
        self.assertEqual(data["breaches"], ["more than one requested view"])
        self.assertFalse((self.work / "draft/final.PNG").exists())
        self.assertEqual((self.out / "images/draft/final.PNG").read_bytes(), b"sheet")

    def simulate(self, code, seconds=10):
        task = self.out / "measured-test"
        task.mkdir()
        for name in ("rubric.md", "notes.md", "other.obj", "revision.md"):
            (task / name).write_text("private" if name != "revision.md" else "edit")
        (task / "brief.md").write_text("Use blank.obj")
        (task / "blank.obj").write_text("input")
        data = checks([check("shells", 1)], [check("surface_error", 0, against="initial")])
        (task / "checks.json").write_text(json.dumps(data))
        (self.host / "guide.md").write_text("test guide")
        (self.host.parent / "kit.json").write_text("{}")
        sitter = self.out / "standin.py"
        sitter.write_text(code)
        _, spec = next(runner.schedule([task], ["neon"], ["measurements"], "python", 1, 1, 1))
        with (mock.patch.object(hosts, "program", return_value=sys.executable),
              mock.patch.object(hosts, "command", return_value=[sys.executable, sitter]) as command,
              mock.patch.object(hosts, "sandbox", side_effect=lambda a: [sys.executable, a[-1]])):
            path, record = runner.run_trial(self.out, task, spec, seconds)
            self.sittings = command.call_count
        self.assertEqual(json.loads(path.read_bytes()), record)
        return path, record

    def test_timeout_skips_revision_and_keeps_partial_cost(self):
        _, trial = self.simulate("""
import time
print('{"event":"step_update","step_update":{"state":"DONE","step_index":1,"usage":{"input_tokens":17}}}', flush=True)
time.sleep(4)
""", seconds=1)
        self.assertEqual(self.sittings, 1)
        self.assertEqual(trial["status"], "complete")
        first, revision = trial["phases"].values()
        self.assertTrue(first["timeout"])
        self.assertEqual(first["failure"], "phase time limit")
        self.assertEqual(first["tokens"]["input_uncached"], 17)
        self.assertTrue(first["tokens_partial"])
        self.assertIsNone(first["comparison"]["same_bytes"])
        self.assertIsNone(first["comparison"]["same_verdicts"])
        self.assertFalse(revision["verified"])
        self.assertFalse(revision["ran"])
        self.assertIn("no first delivery", revision["failure"])
        self.assertNotIn("seconds", revision)
        self.assertNotIn("tokens", revision)
        row = summary.row([revision])
        self.assertEqual((row["failures"], row["not_run"], row["verified"]), (1, 1, 0))
        self.assertEqual(row["seconds"], "NA")

    def test_rebuild_is_not_a_first_delivery(self):
        source = f"from pathlib import Path\nPath('delivery.glb').write_bytes({scene(A=box())!r})"
        path, trial = self.simulate(f"""
from pathlib import Path
Path("model.py").write_text({source!r})
print('{{"event":"init","init":{{"model":"gemini-4-neon-xhigh","permission_mode":"proceed-in-sandbox"}}}}')
print('{{"event":"result","result":{{"status":"SUCCESS"}}}}')
""")
        self.assertEqual(trial["status"], "complete")
        first = trial["phases"]["initial"]
        self.assertTrue(first["rebuild"]["grade"]["accepted"])
        self.assertFalse(first["verified"])
        self.assertIsNone(first["comparison"]["same_verdicts"])
        self.assertEqual(self.sittings, 1)
        self.assertFalse((path.parent / "revision").exists())
        self.assertFalse(trial["phases"]["revision"]["ran"])

    def test_invalid_causes_are_distinct(self):
        path, trial = self.simulate("""
print('{"event":"step_update","step_update":{"tool_name":"run_command","state":"DONE","tool_info":{"parameters":{"CommandLine":"mw ops"}}}}')
print('{"event":"result","result":{"status":"ERROR","error":"output too large"}}')
""")
        self.assertEqual(trial["status"], "invalid")
        self.assertEqual(trial["breaches"], [])
        self.assertTrue(trial["errors"][0]["after_action"])
        self.assertIn("output too large", trial["errors"][0]["message"])
        other = path.parent.parent / "other"
        other.mkdir()
        (other / "trial.json").write_text(json.dumps(dict(status="invalid", breaches=["web request"])))
        with redirect_stdout(io.StringIO()) as output:
            summary.show(self.out)
        self.assertIn("INVALID BREACH", output.getvalue())
        self.assertIn("INVALID SITTING FAILURE", output.getvalue())
        self.assertIn("after tool activity", output.getvalue())
        self.assertIn("output too large", output.getvalue())

    def test_provider_failure_before_actions(self):
        _, trial = self.simulate("print('{\"event\":\"result\",\"result\":{\"status\":\"ERROR\","
                                 "\"error\":\"quota exhausted\"}}')")
        self.assertEqual(trial["status"], "invalid")
        self.assertFalse(trial["breaches"])
        self.assertFalse(trial["errors"][0]["after_action"])
        self.assertIn("quota exhausted", trial["errors"][0]["message"])

    def test_review_findings_and_invalidate(self):
        first, second = ("/" + self.out.name + suffix for suffix in ("-a", "-b"))
        path, trial = self.simulate(f"""
import json
from pathlib import Path
edit = Path("revision.md").exists()
Path("revised.glb" if edit else "delivery.glb").write_bytes({scene(A=box())!r})
Path(".mw-events").mkdir()
Path(".mw-events/1.json").write_text(json.dumps(dict(action="run", ok=True)))
print(json.dumps(dict(event="init", init=dict(model={hosts.MODELS['neon']!r}, permission_mode="proceed-in-sandbox"))))
command = "type {first}" if edit else "cat {first} {second}"
print(json.dumps(dict(event="step_update", step_update=dict(
    tool_name="run_command", state="DONE", tool_info=dict(parameters=dict(CommandLine=command))))))
print(json.dumps(dict(event="result", result=dict(status="SUCCESS"))))
""")
        name = path.parent.name
        self.assertEqual(trial["status"], "complete")
        self.assertEqual(self.sittings, 2)
        self.assertEqual(trial["breaches"], [])
        expected = [("initial", dict(path=p, command=f"cat {first} {second}")) for p in (first, second)]
        expected.append(("revision", dict(path=first, command=f"type {first}")))
        for phase, finding in expected:
            self.assertIn(finding, trial["phases"][phase]["for_review"])

        def cli(*args):
            argv = ["eval.trials", *args, "--out", str(self.out)]
            with mock.patch.object(sys, "argv", argv), redirect_stdout(io.StringIO()) as output:
                self.assertEqual(main(), 0)
            return output.getvalue()

        before = cli("summary")
        self.assertIn("phase\tcondition", before)
        reason = "Reviewed a read of a deleted file"
        start = datetime.now(timezone.utc)
        cli("invalidate", "--trial", name, "--reason", reason)
        saved = json.loads(path.read_bytes())
        stamp = datetime.fromisoformat(saved.pop("invalidated_at"))
        self.assertLessEqual(start, stamp)
        self.assertLessEqual(stamp, datetime.now(timezone.utc))
        self.assertEqual(saved, dict(trial, status="invalid", breaches=["found by review: " + reason]))
        after = cli("summary")
        for report in (before, after):
            self.assertIn("FOR REVIEW\n", report)
            for phase, finding in expected:
                self.assertIn(f"{name}\t{phase}\t{json.dumps(finding)}", report)
        self.assertIn(f"INVALID BREACH\t{path}\tfound by review: {reason}", after)
        self.assertNotIn("phase\tcondition", after)
        with self.assertRaisesRegex(ValueError, "already invalid"):
            cli("invalidate", "--trial", name, "--reason", "overwrite")

    def test_invalidate_requires_name_and_reason(self):
        path = self.out / "trial.json"
        path.write_text('{"status":"complete","breaches":[]}')
        (self.out / "trials").mkdir()
        for name in ("..", "../trials/..", str(self.out)):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "--trial"):
                runner.invalidate(self.out, name, "bad name")
        with self.assertRaisesRegex(ValueError, "--reason"):
            runner.invalidate(self.out, "trial", "  ")
        self.assertEqual(json.loads(path.read_bytes())["status"], "complete")

    def test_two_fresh_sittings_and_summary(self):
        # Sitter and rebuild launchers are stand-ins. Grading and archiving run unchanged.
        known = scene(A=box())
        path, record = self.simulate(f"""
from pathlib import Path
import os, json
known = {known!r}
edit = Path("revision.md").exists()
home = Path(os.environ["HOME"])
assert home == Path(os.environ["USERPROFILE"])
assert home != Path({str(Path.home())!r})
assert not (home / "marker").exists()
(home / "marker").touch()
assert all(not (p / "trials").exists() for p in Path.cwd().parents[:2])
expected = {{"brief.md", "blank.obj", "guide.md"}}
if edit:
    expected.update(["revision.md", "model.py", "delivery.glb", "previous-home", "draft"])
    assert Path("previous-home").read_text() != str(home)
    assert not Path(Path("previous-home").read_text()).exists()
    assert Path("draft/notes.txt").read_text() == "keep"
assert set(os.listdir()) == expected
assert Path("blank.obj").read_text() == "input"
assert "private" not in Path("guide.md").read_text()
if edit:
    Path("delivery.glb").write_bytes(b"destroyed")
    assert Path("model.py").exists()
output = "revised.glb" if edit else "delivery.glb"
Path("model.py").write_text("from pathlib import Path\\n"
    "assert all(not (p / 'trials').exists() for p in Path.cwd().parents[:2])\\n"
    f"Path({{output!r}}).write_bytes({{known!r}})")
Path(output).write_bytes(known)
Path(".mw-events").mkdir()
Path(".mw-events/1.json").write_text(json.dumps(dict(action="run", ok=True, peak_bytes=30)))
if not edit:
    Path("previous-home").write_text(str(home))
    Path("draft").mkdir()
    Path("draft/notes.txt").write_text("keep")
else:
    image = Path("requested.png")
    image.write_bytes(b"picture")
    Path(".mw-events/2.json").write_text(json.dumps(dict(
        action="sheet", ok=True, path=str(image.resolve()), peak_bytes=42)))
print(json.dumps(dict(event="init",init=dict(model={hosts.MODELS['neon']!r},permission_mode="proceed-in-sandbox"))))
print(json.dumps(dict(event="result",result=dict(status="SUCCESS",usage=dict(input_tokens=50)))))
""")
        self.assertEqual(record["status"], "complete", (record["breaches"], record["errors"]))
        self.assertEqual(self.sittings, 2)
        self.assertEqual((path.parent / "revision/requested.png").read_bytes(), b"picture")
        self.assertEqual(len(record["phases"]["revision"]["requested_views"]), 1)
        self.assertEqual(record["phases"]["revision"]["sheet_count"], 0)
        prompt = (path.parent / "revision/prompt.txt").read_text()
        self.assertIn("requested.png", prompt)
        self.assertIn("view-only revision must write revised.glb", prompt)
        self.assertIn("including a requested view", prompt)
        self.assertEqual((path.parent / "initial/delivery.glb").read_bytes(), known)
        for p in record["phases"].values():
            self.assertTrue(p["verified"], p)
            self.assertTrue(p["comparison"]["same_bytes"])
            self.assertIn("images", p["missing"])
            self.assertEqual(p["delivery"]["checks"]["shells"], "pass")
        repeat = json.loads(path.read_bytes())
        repeat["repeat"] = 2
        repeat["phases"]["revision"]["verified"] = False
        repeat["phases"]["revision"]["tokens"]["input_uncached"] = 150
        rows = dict(summary.tables([record, repeat, dict(record, status="invalid")]))
        self.assertEqual(len(rows), 4)
        row = rows[("revision", "measurements", "neon", "python", "measured", "ALL")]
        self.assertEqual(row["n"], 2)
        self.assertEqual(row["failures"], 1)
        self.assertEqual(row["input_uncached"], "100.00[50.00..150.00]")
        self.assertEqual(row["input_uncached/verified"], "200.00")
        self.assertEqual(row["images"], "NA (missing=2, partial=0)")
        extra = dict(record, assignment="measured-extra")
        rows = dict(summary.tables([record, repeat, extra]))
        reduced = rows[("revision", "measurements", "neon", "python", "measured",
                        "without measured-extra")]
        self.assertEqual(reduced, row)
