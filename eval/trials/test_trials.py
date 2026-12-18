"""Offline runner tests, including real subprocesses and the independent grader."""

import json
import os
from pathlib import Path
import sys
import unittest
from unittest import mock

from eval.trials import events, hosts, runner, summary
from eval.trials.__main__ import outside_repo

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

    def read(self, *records, sitter="astra"):
        self.events.write_text("".join(json.dumps(e) + "\n" for e in records))
        return events.read_events(self.events, self.work, self.host, sitter)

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
        for bad in ("cat ../notes", "Get-Content ..\\secret", "ls /etc", "dir C:\\Temp",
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
        self.assertGreaterEqual(len(data["audit"]), 3)
        self.assertTrue(self.read(dict(event="init", init=dict(model="wrong")), sitter="neon")["audit"])

    def test_sandbox_denial_despite_success_envelope(self):
        init = dict(event="init", init=dict(model=hosts.MODELS["neon"],
                                            permission_mode="proceed-in-sandbox"))
        tool = dict(event="step_update", step_update=dict(
            tool_name="run_command", state="DONE", tool_info=dict(
                parameters=dict(CommandLine="mw ops"), output="Access is denied.\r\n")))
        end = dict(event="result", result=dict(status="SUCCESS", denied_actions=[dict(action="command")]))
        data = self.read(init, tool, end, sitter="neon")
        self.assertTrue(data["completed"])
        self.assertIn("sandbox denied command: mw ops", data["audit"])
        self.assertIn("session reported denied actions", data["audit"])

    def test_fresh_profiles_and_explicit_model_selection(self):
        with mock.patch.object(hosts, "program", side_effect=lambda name: name):
            for sitter in hosts.MODELS:
                args = hosts.command(sitter, self.work, self.host, "model")
                self.assertEqual(args[args.index("--model")+1], hosts.MODELS[sitter])
                self.assertIn("--sandbox", args)
                if sitter == "astra":
                    self.assertIn("--ignore-user-config", args)
                    self.assertIn("model_reasoning_effort=xhigh", args)
                else:
                    self.assertIn("--no-server", args)
                    self.assertIn("xhigh", args)
                    self.assertIn("read_url(*)", args[args.index("--settings")+1])

    def test_counts_repeated_sheets_and_failed_runs(self):
        for i, action in enumerate(["run", "sheet", "sheet", "sheet", "run"]):
            (self.work / f"{i}.json").write_text(json.dumps(dict(
                action=action, ok=i != 0, peak_bytes=i + 1, path="same.png")))
        for budget in (0, 2):
            data = events.metrics(self.work, [], budget)
            self.assertEqual(data["sheet_count"], 3)
            self.assertIsNone(data["sheets"][0]["viewed"])
            self.assertIn("exceed", data["breaches"][0])
            self.assertEqual((data["runs"], data["failed_runs"], data["peak_bytes"]), (2, 1, 5))
        (self.work / "2.json").unlink()
        self.assertFalse(events.metrics(self.work, [], 2)["breaches"])

    def test_wall_limit(self):
        result = hosts.launch([sys.executable, "-c", "import time; time.sleep(60)"],
                              self.work, os.environ, .15, self.events, self.out / "err")
        self.assertTrue(result["timeout"])
        self.assertLess(result["seconds"], 5)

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

    def test_two_fresh_sessions_and_summary(self):
        # Sitter and rebuild launchers are stand-ins. Grading and archiving run unchanged.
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
        known = scene(A=box())
        sitter = self.out / "standin.py"
        sitter.write_text(f"""
from pathlib import Path
import os, json
known = {known!r}
edit = Path("revision.md").exists()
expected = {{"brief.md", "blank.obj", "guide.md"}}
if edit:
    expected.update(["revision.md", "model.py", "delivery.glb"])
assert set(os.listdir()) == expected
assert Path("blank.obj").read_text() == "input"
assert "private" not in Path("guide.md").read_text()
if edit:
    Path("delivery.glb").write_bytes(b"destroyed")
    assert Path("model.py").exists()
output = "revised.glb" if edit else "delivery.glb"
Path("model.py").write_text(f"from pathlib import Path\\nPath({{output!r}}).write_bytes({{known!r}})")
Path(output).write_bytes(known)
Path(".mw-events").mkdir()
Path(".mw-events/1.json").write_text(json.dumps(dict(action="run", ok=True, peak_bytes=30)))
print(json.dumps(dict(event="init",init=dict(model={hosts.MODELS['neon']!r},permission_mode="proceed-in-sandbox"))))
print(json.dumps(dict(event="result",result=dict(status="SUCCESS",usage=dict(input_tokens=50)))))
""")
        _, spec = next(runner.schedule([task], ["neon"], ["measurements"], "python", 1, 1, 1))
        with (mock.patch.object(hosts, "program", return_value=sys.executable),
              mock.patch.object(hosts, "command", return_value=[sys.executable, sitter]),
              mock.patch.object(hosts, "sandbox", side_effect=lambda a: [sys.executable, a[-1]])):
            path, record = runner.run_trial(self.out, task, spec, 10)
        self.assertEqual(record["status"], "complete", record["breaches"])
        self.assertEqual((path.parent / "initial/delivery.glb").read_bytes(), known)
        for p in record["phases"].values():
            self.assertTrue(p["verified"], p)
            self.assertTrue(p["comparison"]["same_bytes"])
            self.assertIn("images", p["missing"])
            self.assertEqual(p["delivery"]["checks"]["shells"], "pass")
        repeat = json.loads(path.read_bytes())
        repeat["repeat"] = 2
        repeat["phases"]["revision"]["verified"] = False
        repeat["phases"]["revision"]["tokens"]["input"] = 150
        rows = dict(summary.tables([record, repeat, dict(record, status="invalid")]))
        self.assertEqual(len(rows), 4)
        row = rows[("revision", "measurements", "neon", "python", "measured", "ALL")]
        self.assertEqual(row["n"], 2)
        self.assertEqual(row["failures"], 1)
        self.assertEqual(row["input"], "100.00[50.00..150.00]")
        self.assertEqual(row["input/verified"], "200.00")
        self.assertEqual(row["images"], "NA")
        extra = dict(record, assignment="measured-extra")
        rows = dict(summary.tables([record, repeat, extra]))
        reduced = rows[("revision", "measurements", "neon", "python", "measured",
                        "without measured-extra")]
        self.assertEqual(reduced, row)
