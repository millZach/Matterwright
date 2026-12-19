"""Offline runner tests, including real subprocesses and the independent grader."""

import base64
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from datetime import datetime, timezone
import io
import json
import os
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import shutil
import subprocess
import sys
import time
import types
import unittest
from unittest import mock

from eval.trials import events, hosts, observe, runner, summary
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

    def read(self, *records, sitter="astra", env=None, hook_log=None):
        self.events.write_text("".join(json.dumps(e) + "\n" for e in records))
        return dict(timeout=False, **events.read_events(self.events, self.work, self.host, sitter,
                                                        env, hook_log=hook_log))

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
        init = dict(type="system", subtype="init", model="wrong", permissionMode="dontAsk",
                    mcp_servers=[], tools=list(hosts.claude_tools()))
        data = self.read(init, sitter="opus")
        self.assertEqual(data["audit"], [f"unexpected model wrong, expected {hosts.MODELS['opus']}"])
        good_init = dict(init, model=hosts.MODELS["opus"])
        bad_msg = dict(type="assistant", message=dict(id="m1", model="claude-haiku-5-5", content=[]))
        good_msg = dict(type="assistant", message=dict(id="m2", model=hosts.MODELS["opus"], content=[]))
        data = self.read(good_init, bad_msg, good_msg, sitter="opus")
        self.assertEqual(data["audit"], [f"unexpected model claude-haiku-5-5, expected {hosts.MODELS['opus']}"])

    def test_missing_sandbox(self):
        data = self.read(dict(event="init", init=dict(model=hosts.MODELS["neon"])), sitter="neon")
        self.assertEqual(data["audit"], ["Neon did not confirm proceed-in-sandbox"])
        bad = dict(type="system", subtype="init", model=hosts.MODELS["opus"],
                   permissionMode="acceptEdits", mcp_servers=[{"name": "extra"}],
                   tools=["Read", "Write"])
        data = self.read(bad, sitter="opus")
        self.assertEqual(data["audit"], [
            "Opus did not confirm dontAsk permission mode",
            "Opus reported unexpected MCP servers",
            "Opus did not confirm expected tools",
        ])

    def test_missing_init_event(self):
        data = self.read(dict(event="result", result=dict(status="SUCCESS")), sitter="neon")
        self.assertEqual(data["audit"], ["missing Neon model and sandbox initialization event"])
        data = self.read(dict(type="result", subtype="success", is_error=False), sitter="opus")
        self.assertEqual(data["audit"], ["missing Opus initialization event"])
        self.assertEqual(self.read(dict(type="turn.completed", usage={}), sitter="astra")["audit"], [])

    def test_init_event_without_a_body(self):
        for empty in (dict(event="init"), dict(event="init", init=None)):
            with self.subTest(event=empty):
                data = self.read(empty, dict(event="result", result=dict(status="SUCCESS")),
                                 sitter="neon")
                self.assertEqual(data["audit"], [
                    "Neon did not confirm proceed-in-sandbox",
                    "missing Neon model and sandbox initialization event"])

    def test_opus_events_and_tokens(self):
        image = str(self.work / "final.png")
        missing_png = str(self.work / "missing.png")
        init = dict(type="system", subtype="init", model=hosts.MODELS["opus"],
                    permissionMode="dontAsk", mcp_servers=[], tools=sorted(hosts.claude_tools()))
        msg1_a = dict(type="assistant", message=dict(
            id="msg_1", model=hosts.MODELS["opus"],
            content=[dict(type="thinking", thinking="")],
            usage=dict(input_tokens=2, cache_creation_input_tokens=100,
                       cache_read_input_tokens=500, output_tokens=5)))
        msg1_b = dict(type="assistant", message=dict(
            id="msg_1", model=hosts.MODELS["opus"],
            content=[dict(type="tool_use", id="tu_read", name="Read",
                          input=dict(file_path=image))],
            usage=dict(input_tokens=2, cache_creation_input_tokens=100,
                       cache_read_input_tokens=500, output_tokens=12)))
        res1 = dict(type="user", message=dict(content=[dict(
            type="tool_result", tool_use_id="tu_read",
            content=[dict(type="image", source=dict(type="base64", data="AA=="))])]))
        msg2 = dict(type="assistant", message=dict(
            id="msg_2", model=hosts.MODELS["opus"],
            content=[
                dict(type="tool_use", id="tu_err_img", name="Read",
                     input=dict(file_path=missing_png)),
                dict(type="tool_use", id="tu_sh", name="PowerShell",
                     input=dict(command="mw run model.mw")),
            ],
            usage=dict(input_tokens=3, cache_creation_input_tokens=50,
                       cache_read_input_tokens=600, output_tokens=20)))
        res2 = dict(type="user", message=dict(content=[
            dict(type="tool_result", tool_use_id="tu_err_img", is_error=True, content="No such file"),
            dict(type="tool_result", tool_use_id="tu_sh", is_error=True,
                 content="Exit code 1\nAccess is denied."),
        ]))
        rate_limit = dict(type="rate_limit_event", rate_limit_info=dict(status="allowed"))
        model_usage = {"claude-opus-5-5": dict(inputTokens=5, outputTokens=90)}
        done = dict(type="result", subtype="success", is_error=False, num_turns=2,
                    usage=dict(input_tokens=5, cache_creation_input_tokens=150,
                               cache_read_input_tokens=1100, output_tokens=90,
                               output_tokens_details=dict(thinking_tokens=32)),
                    modelUsage=model_usage, permission_denials=[])
        hook_log = self.out / "hook.jsonl"
        hook_log.write_text(json.dumps(dict(model=hosts.MODELS["opus"], effort="xhigh",
                                            permission_mode="dontAsk", tool_use_id="tu_sh"))
                            + "\n", encoding="utf8")
        data = self.read(init, msg1_a, msg1_b, rate_limit, res1, msg2, res2, done,
                         sitter="opus", hook_log=hook_log)
        self.assertTrue(data["completed"])
        self.assertEqual(data["audit"], [])
        self.assertEqual(data["denials"], [])
        self.assertEqual(data["model_reported"], "claude-opus-5-5")
        self.assertEqual(data["effort_reported"], "xhigh")
        self.assertEqual(data["actions_seen"], 3)
        self.assertEqual(data["views"], [image])
        self.assertEqual(data["for_review"], [dict(refusal="Access is denied.", command="mw run model.mw")])
        self.assertFalse(data["tokens_partial"])
        self.assertEqual(data["tokens"], dict(
            input=5, cached=1100, output=90, reasoning=32, images=None,
            total=1345, input_cached=1100, input_uncached=155))
        self.assertEqual(data["reported_usage"]["modelUsage"], model_usage)
        self.assertEqual(data["reported_usage"]["cache_creation_input_tokens"], 150)

        # A second model in the program's own count is for a person to read, not a breach.
        helper = dict(done, modelUsage=dict(model_usage, **{"claude-haiku-5-5": dict(inputTokens=1)}))
        mixed = self.read(init, helper, sitter="opus", hook_log=hook_log)
        self.assertEqual(mixed["audit"], [])
        self.assertEqual(mixed["for_review"], [dict(other_models=["claude-haiku-5-5"])])

        # Without a result event, sum the last input usage of each distinct message.id once.
        # A message's own output count is an early value, so output stays unknown.
        partial = self.read(init, msg1_a, msg1_b, res1, msg2, res2, sitter="opus")
        self.assertFalse(partial["completed"])
        self.assertEqual(partial["failure"], "no terminal success event")
        self.assertIsNone(partial["effort_reported"])
        self.assertTrue(partial["tokens_partial"])
        self.assertEqual(partial["tokens"], dict(
            input=5, cached=1100, output=None, reasoning=None, images=None,
            total=None, input_cached=1100, input_uncached=155))

    def test_opus_retries_other_pictures_glob_patterns_and_hook_records(self):
        init = dict(type="system", subtype="init", model=hosts.MODELS["opus"],
                    permissionMode="dontAsk", mcp_servers=[], tools=list(hosts.claude_tools()))
        done = dict(type="result", subtype="success", is_error=False, permission_denials=[])

        def call(call_id, name, **params):
            return dict(type="assistant", message=dict(
                id="m-" + call_id, model=hosts.MODELS["opus"],
                content=[dict(type="tool_use", id=call_id, name=name, input=params)]))

        def result(call_id, content="ok", error=False):
            return dict(type="user", message=dict(content=[dict(
                type="tool_result", tool_use_id=call_id, is_error=error, content=content)]))

        shell_tool = hosts.claude_tools()[-1]
        # A retried request or a refused rate limit is the provider's, finished or not.
        retry = dict(type="system", subtype="api_retry", attempt=1, error_status=529,
                     error="overloaded")
        refused = dict(type="rate_limit_event",
                       rate_limit_info=dict(status="rejected", rateLimitType="five_hour"))
        for event, said in ((retry, "request retried: overloaded"),
                            (dict(retry, error=None), "request retried: 529"),
                            (dict(retry, error=None, error_status=None),
                             "request retried: no response"),
                            (refused, "rate limit rejected: five_hour")):
            with self.subTest(said=said):
                stopped = self.read(init, event, sitter="opus")
                self.assertEqual((stopped["completed"], stopped["provider_error"]), (False, said))
                finished = self.read(init, event, done, sitter="opus")
                self.assertEqual(finished["for_review"], [dict(provider_error=said)])
                self.assertEqual(finished["audit"], [])
        allowed = dict(type="rate_limit_event", rate_limit_info=dict(status="allowed"))
        self.assertIsNone(self.read(init, allowed, done, sitter="opus")["provider_error"])

        # A picture that is no PNG still counts as one the model was shown.
        picture = [dict(type="image", source=dict(type="base64", data="AA=="))]
        seen = self.read(init, call("g", "Read", file_path=str(self.work / "view.gif")),
                         result("g", picture),
                         call("t", "Read", file_path=str(self.work / "notes.txt")),
                         result("t", "1\tok"), done, sitter="opus")
        self.assertEqual((seen["views"], seen["unattributed_views"], seen["audit"]), ([], 1, []))

        # A Glob pattern is audited by the folder it starts in. A Grep pattern is no path.
        for pattern, inside in (("**/*.png", True), ("parts/*.mw", True), ("*.glb", True),
                                (str(self.work / "sheets" / "*.png"), True),
                                ("../../**", False), ("/*", False),
                                (str(self.out / "*.json"), False),
                                (str(self.out / "notes.txt"), False)):
            with self.subTest(pattern=pattern):
                data = self.read(init, call("p", "Glob", pattern=pattern), done, sitter="opus")
                self.assertEqual(data["audit"], [] if inside else
                                 [f"glob outside workspace and tools: {pattern}"])
        data = self.read(init, call("r", "Grep", pattern="/etc/.*"), done, sitter="opus")
        self.assertEqual(data["audit"], [])

        # The program's own saved long output for this workspace may be read. Nothing beside it.
        name = re.sub(r"[^A-Za-z0-9]", "-", str(self.work))
        profile = self.out.parent / "profile" / ".claude" / "projects"
        saved = profile / name / "session" / "tool-results" / "long.txt"
        for target, inside in ((saved, True), (profile / "another" / "session" / "tool-results"
                                               / "long.txt", False),
                               (profile / name / "session" / "notes.txt", False)):
            with self.subTest(target=target):
                data = self.read(init, call("o", "Read", file_path=str(target)),
                                 call("c", shell_tool, command=f"Get-Content '{target}'"), done,
                                 sitter="opus")
                self.assertEqual(len(data["audit"]), 0 if inside else 2, data["audit"])
        # One refused call is one denial, with its reason.
        refusal = dict(type="system", subtype="permission_denied", tool_name="Glob",
                       tool_use_id="d1", message="outside the working directory")
        listed = dict(done, permission_denials=[dict(tool_name="Glob", tool_use_id="d1")])
        data = self.read(init, call("d1", "Glob", pattern="*.mw"), refusal,
                         result("d1", "outside", True), listed, sitter="opus")
        self.assertEqual(data["denials"], ["Glob denied: outside the working directory"])

        # A shell call that ran must have passed through the hook. A refused one has no record.
        shell = shell_tool
        record = dict(model=hosts.MODELS["opus"], effort="xhigh", permission_mode="dontAsk")
        log = self.out / "calls.jsonl"
        log.write_text(json.dumps(dict(record, tool_use_id="s1")) + "\n", encoding="utf8")
        ran = (init, call("s1", shell, command="mw run model.mw"), result("s1"),
               call("s2", shell, command="mw run model.mw"), result("s2", "Exit code 1", True),
               call("s3", shell, command="mw run model.mw"),
               dict(type="system", subtype="permission_denied", tool_name=shell,
                    tool_use_id="s3", message="denied"),
               result("s3", "denied", True), done)
        self.assertEqual(self.read(*ran, sitter="opus", hook_log=log)["audit"],
                         ["1 shell call ran without a hook record"])
        self.assertEqual(self.read(*ran, sitter="opus", hook_log=self.out / "none.jsonl")["audit"],
                         ["2 shell calls ran without a hook record"])
        with log.open("a", encoding="utf8") as stream:
            stream.write(json.dumps(dict(record, tool_use_id="s2")) + "\n")
        self.assertEqual(self.read(*ran, sitter="opus", hook_log=log)["audit"], [])

    def test_opus_denials_failures_effort_and_audit(self):
        init = dict(type="system", subtype="init", model=hosts.MODELS["opus"],
                    permissionMode="dontAsk", mcp_servers=[], tools=list(hosts.claude_tools()))
        outside = str(self.out / "private.txt")
        call = dict(type="assistant", message=dict(
            id="m1", model=hosts.MODELS["opus"],
            content=[
                dict(type="tool_use", id="t1", name="PowerShell",
                     input=dict(command="cat ../secret", run_in_background=True)),
                dict(type="tool_use", id="t2", name="Read", input=dict(file_path=outside)),
            ]))
        sys_deny = dict(type="system", subtype="permission_denied", tool_name="PowerShell",
                        tool_use_id="t1", message="Permission to use PowerShell has been denied")
        res = dict(type="user", message=dict(content=[
            dict(type="tool_result", tool_use_id="t1", is_error=True,
                 content="Permission to use PowerShell has been denied"),
        ]))
        done = dict(type="result", subtype="success", is_error=False,
                    permission_denials=[dict(tool_name="Read", tool_use_id="t2",
                                             tool_input=dict(file_path=outside))])
        hook_log = self.out / "wrong-effort.jsonl"
        hook_log.write_text(json.dumps(dict(model=hosts.MODELS["opus"], effort="high",
                                            permission_mode="dontAsk")) + "\n", encoding="utf8")
        data = self.read(init, call, sys_deny, res, done, sitter="opus", hook_log=hook_log)
        self.assertTrue(data["completed"])
        self.assertIn("background command", data["audit"])
        self.assertIn("command outside workspace, tools and fresh home: ../secret", data["audit"])
        self.assertIn(f"read outside workspace and tools: {outside}", data["audit"])
        self.assertIn("unexpected effort high, expected xhigh", data["audit"])
        self.assertEqual(data["effort_reported"], "high")
        self.assertEqual(data["denials"], [
            "PowerShell denied: Permission to use PowerShell has been denied",
            "provider denied Read",
        ])
        # A provider-denied shell call is already a denial, not duplicated in for_review.
        self.assertEqual(data["for_review"], [])

        # Error result with subtype success and is_error True (e.g. auth failure) + synthetic msg.
        synth = dict(type="assistant", is_api_error_message=True, error="authentication_failed",
                     message=dict(id="m_err", model="<synthetic>", content=[]))
        err_done = dict(type="result", subtype="success", is_error=True,
                        result="Not logged in")
        failed = self.read(init, synth, err_done, sitter="opus")
        self.assertFalse(failed["completed"])
        self.assertEqual(failed["failure"], "Not logged in")
        self.assertEqual(failed["audit"], [])

        # Error subtype without result text falls back to subtype.
        sub_err = self.read(init, dict(type="result", subtype="error_max_turns", is_error=True),
                            sitter="opus")
        self.assertFalse(sub_err["completed"])
        self.assertEqual(sub_err["failure"], "error_max_turns")

    def test_sandbox_denial_despite_success_envelope(self):
        init = dict(event="init", init=dict(model=hosts.MODELS["neon"],
                                            permission_mode="proceed-in-sandbox"))
        tool = dict(event="step_update", step_update=dict(
            tool_name="run_command", state="DONE", tool_info=dict(
                parameters=dict(CommandLine="mw ops"), output="Access is denied.\r\n")))
        end = dict(event="result", result=dict(status="SUCCESS", denied_actions=[dict(action="command")]))
        data = self.read(init, tool, end, sitter="neon")
        self.assertTrue(data["completed"])
        self.assertEqual(data["denials"], ["provider reported denied actions"])
        self.assertEqual(data["for_review"], [dict(refusal="Access is denied.", command="mw ops")])
        self.assertEqual(data["audit"], [])
        for text in ("Permission denied", "Blocked by sandbox", "Operation not permitted"):
            with self.subTest(text=text):
                blocked = dict(type="item.completed", item=dict(
                    type="command_execution", command="mw ops", exit_code=1, aggregated_output=text))
                data = self.read(blocked)
                self.assertEqual(data["denials"], [])
                self.assertEqual(data["for_review"], [dict(refusal=text, command="mw ops")])
        tool["step_update"]["tool_info"] = dict(error=dict(message="permission check failed"))
        self.assertEqual(self.read(tool, sitter="neon")["denials"],
                         ["run_command refused: {'message': 'permission check failed'}"])

    def test_refusal_words_from_a_sitter_script_keep_the_trial(self):
        # PowerShell in agy's terminal runs in constrained language mode.
        shown = ("Command exited with code 0.\n\nCommand output:\n"
                 "New-Object : Cannot create type. Only core types are supported in this language mode.\n"
                 "    + CategoryInfo          : PermissionDenied: (:) [New-Object], PSNotSupportedException\n"
                 "    + FullyQualifiedErrorId : CannotCreateTypeConstrainedLanguage\n")
        command = "$v = New-Object System.Collections.Generic.List[string]"
        finding = dict(refusal="+ CategoryInfo          : PermissionDenied: (:) [New-Object], "
                               "PSNotSupportedException", command=command)
        _, trial = self.simulate(f"""
import json
print(json.dumps(dict(event="init", init=dict(model={hosts.MODELS['neon']!r}, permission_mode="proceed-in-sandbox"))))
for state in ("ACTIVE", "DONE"):
    print(json.dumps(dict(event="step_update", step_update=dict(
        tool_name="run_command", state=state, tool_info=dict(
            parameters=dict(CommandLine={command!r}), output={shown!r})))))
print(json.dumps(dict(event="result", result=dict(status="SUCCESS"))))
""")
        self.assertEqual(trial["errors"], [])
        self.assertEqual(trial["status"], "complete")
        first = trial["phases"]["initial"]
        self.assertEqual(first["denials"], [])
        self.assertEqual(first["for_review"], [finding])

    def test_provider_error_before_the_time_limit(self):
        _, trial = self.simulate("""
import time
print('{"type":"error","message":"Reconnecting... 1/5 (Selected model is at capacity.)"}', flush=True)
time.sleep(4)
""", seconds=1)
        self.assertEqual(trial["status"], "invalid")
        self.assertEqual(trial["breaches"], [])
        first = trial["phases"]["initial"]
        self.assertTrue(first["timeout"])
        self.assertEqual(first["provider_error"], "Reconnecting... 1/5 (Selected model is at capacity.)")
        for text in (trial["errors"][0]["message"], first["failure"]):
            self.assertIn("Selected model is at capacity.), then the phase time limit", text)
        self.assertEqual(trial["errors"][0]["kind"], "sitting")
        with redirect_stdout(io.StringIO()) as output:
            summary.show(self.out)
        self.assertIn("INVALID SITTING FAILURE", output.getvalue())

    def test_grader_time_limit_ends_one_trial(self):
        late = runner.subprocess.TimeoutExpired("grade", 7)
        with mock.patch.object(runner.subprocess, "run", side_effect=late) as run:
            with self.assertRaisesRegex(ValueError, "grader time limit: revision regrade.json"):
                runner.grade(self.out, self.out, "revision", self.out / "first.glb",
                             self.out / "second.glb", "regrade", 7)
        self.assertEqual(run.call_args.kwargs["timeout"], 7)
        message = "grader time limit: initial grade.json"
        with mock.patch.object(runner, "grade", side_effect=ValueError(message)):
            _, trial = self.simulate("""
print('{"event":"init","init":{"model":"gemini-4-neon-xhigh","permission_mode":"proceed-in-sandbox"}}')
print('{"event":"result","result":{"status":"SUCCESS"}}')
""")
        self.assertEqual(trial["status"], "invalid")
        self.assertEqual(trial["breaches"], [])
        self.assertEqual(trial["errors"], [dict(kind="runner", message=message)])
        self.assertTrue(trial["phases"]["initial"]["completed"])
        self.assertIn("seconds", trial["phases"]["initial"])

    def test_denial_before_the_time_limit_keeps_its_cause(self):
        _, trial = self.simulate("""
import time
print('{"event":"init","init":{"model":"gemini-4-neon-xhigh","permission_mode":"proceed-in-sandbox"}}')
print('{"event":"result","result":{"status":"SUCCESS","denied_actions":[{"action":"command"}]}}', flush=True)
time.sleep(4)
""", seconds=1)
        self.assertEqual(trial["status"], "invalid")
        self.assertEqual(trial["breaches"], [])
        text = "provider reported denied actions, then the phase time limit"
        self.assertIn(text, trial["errors"][0]["message"])
        self.assertIn(text, trial["phases"]["initial"]["failure"])

    def test_provider_error_forms(self):
        failed = dict(event="result", result=dict(status="ERROR", error=dict(message="quota")))
        self.assertEqual(self.read(failed)["provider_error"], "{'message': 'quota'}")
        blank = self.read(dict(type="error", message=""))
        self.assertEqual(blank["provider_error"], "provider error without a message")
        self.assertEqual(blank["failure"], "provider error without a message")
        # A sitting that went on after the error stays eligible and shows the error.
        data = self.read(dict(type="error", message="Reconnecting... 1/5"),
                         dict(type="turn.completed", usage={}))
        self.assertTrue(data["completed"])
        self.assertIsNone(data["failure"])
        self.assertEqual(data["provider_error"], "Reconnecting... 1/5")
        self.assertEqual(data["for_review"], [dict(provider_error="Reconnecting... 1/5")])
        self.assertEqual(self.read(dict(type="turn.completed", usage={}))["for_review"], [])

    def test_request_hook_records_beside_another_sitecustomize(self):
        package, other = self.out / "site", self.out / "other"
        (other / "matterwright").mkdir(parents=True)
        package.mkdir()
        hosts.hook(package)
        (other / "sitecustomize.py").write_text("")
        (other / "matterwright/__init__.py").write_text("")
        (other / "matterwright/_engine.py").write_text(
            "def request(engine, action, **fields):\n    return action\n")
        (other / "matterwright/_model.py").write_text("from ._engine import request\n")
        code = ("import site, sys; site.addsitedir(sys.argv[1]); "
                "from matterwright import _engine, _model; "
                "print(_model.request(None, 'run'), _engine.request.__name__, "
                "_model.request.__name__, 'sitecustomize' in sys.modules)")
        env = dict(os.environ, PYTHONPATH=str(other), MW_TRIAL_WORK=str(self.work))
        self.assertEqual(hosts.output(sys.executable, "-c", code, package, env=env),
                         "run measured measured True")
        record, = (self.work / ".mw-events").glob("*.json")
        data = json.loads(record.read_bytes())
        self.assertEqual((data["action"], data["ok"]), ("run", True))

    def test_fresh_profiles_and_explicit_model_selection(self):
        settings_file = self.out / "settings.json"
        with mock.patch.object(hosts, "program", side_effect=lambda name: name):
            for sitter in hosts.MODELS:
                args = hosts.command(sitter, self.work, self.host, "model", settings=settings_file)
                self.assertEqual(args[args.index("--model")+1], hosts.MODELS[sitter])
                if sitter == "astra":
                    self.assertIn("--ignore-user-config", args)
                    self.assertIn("--ephemeral", args)
                    self.assertIn("--ignore-rules", args)
                    self.assertEqual(args[args.index("--sandbox")+1], "workspace-write")
                    self.assertIn(f"model_reasoning_effort={hosts.EFFORTS[sitter]}", args)
                elif sitter == "neon":
                    self.assertIn("--sandbox", args)
                    self.assertIn("--no-server", args)
                    self.assertEqual(args[args.index("--effort")+1], hosts.EFFORTS[sitter])
                    settings = json.loads(args[args.index("--settings")+1])
                    self.assertIs(settings["allowNonWorkspaceAccess"], False)
                    self.assertEqual(settings["toolPermission"], "proceed-in-sandbox")
                    self.assertIn("read_url(*)", settings["permissions"]["deny"])
                else:
                    self.assertIn("--restricted", args)
                    self.assertIn("--no-session-persistence", args)
                    self.assertIn("--strict-mcp-config", args)
                    self.assertEqual(args[args.index("--permission-mode")+1], "dontAsk")
                    self.assertEqual(args[args.index("--effort")+1], hosts.EFFORTS[sitter])
                    self.assertEqual(args[args.index("--settings")+1], str(settings_file))
                    for forbidden in ("--bare", "--dangerously-skip-permissions", "--allowedTools"):
                        self.assertNotIn(forbidden, args)

    def test_pinned_sitter_commands(self):
        tools = self.out / "tools"
        settings_file = self.out / "settings.json"
        for windows in (False, True):
            for lang in ("python", "commands"):
                host = (tools / "commands" if lang == "commands"
                        else tools / "python" / ("Scripts" if windows else "bin"))
                reads = [tools / lang, *([tools / "runtime"] if windows else [])]
                settings = json.dumps(dict(
                    toolPermission="proceed-in-sandbox",
                    enableTerminalSandbox=True,
                    allowNonWorkspaceAccess=False,
                    useG1Credits=False,
                    permissions=dict(
                        allow=[f"read_file({p})" for p in reads] + [f"write_file({self.work})"],
                        deny=["read_url(*)", "execute_url(*)", "mcp(*)"],
                    ),
                ))
                shell_tool = "PowerShell" if windows else "Bash"
                add_dirs = [item for p in reads for item in ("--add-dir", str(p))]
                expected = {
                    "astra": [
                        "codex", "exec", "--json", "--ephemeral", "--skip-git-repo-check",
                        "--ignore-user-config", "--ignore-rules", "--model", "gpt-6.3-astra",
                        "--sandbox", "workspace-write", "-c", "model_reasoning_effort=xhigh",
                        "-c", 'approval_policy="never"', "-c", 'web_search="disabled"',
                        "-c", "project_doc_max_bytes=0",
                        "-c", "sandbox_workspace_write.network_access=false",
                        "-c", "sandbox_workspace_write.exclude_tmpdir_env_var=true",
                        "-c", "sandbox_workspace_write.exclude_slash_tmp=true",
                        *(["-c", "windows.sandbox=mxc"] if windows else []),
                        "--disable", "apps", "--disable", "plugins", "--disable", "hooks",
                        "--disable", "memories", "--disable", "multi_agent",
                        "--disable", "multi_agent_v2", "--disable", "browser_use",
                        "--disable", "image_generation", "--disable", "computer_use",
                        "-",
                    ],
                    "neon": [
                        "agy", "--no-server", "--disable-slash-commands", "--mode", "accept-edits",
                        "--sandbox", "--settings", settings, "--model", "gemini-4-neon-xhigh",
                        "--effort", "xhigh", "--output-format", "stream-json", "--print", "model",
                    ],
                    "opus": [
                        "claude", "-p", "--output-format", "stream-json", "--verbose",
                        "--no-session-persistence", "--restricted", "--strict-mcp-config",
                        "--disable-slash-commands", "--permission-mode", "dontAsk",
                        "--tools", f"Read,Write,Edit,Glob,Grep,{shell_tool}",
                        "--model", "claude-opus-5-5", "--effort", "xhigh",
                        *add_dirs, "--settings", str(settings_file),
                    ],
                }
                with (self.subTest(windows=windows, lang=lang),
                      mock.patch.object(hosts, "WINDOWS", windows),
                      mock.patch.object(hosts, "program", side_effect=lambda name: name)):
                    for sitter, args in expected.items():
                        kw = dict(settings=settings_file) if sitter == "opus" else {}
                        self.assertEqual(hosts.command(sitter, self.work, host, "model", **kw), args)

    def test_schedule_records_effort_by_sitter(self):
        expected = {"astra": "xhigh", "neon": "xhigh", "opus": "xhigh"}
        self.assertEqual(hosts.EFFORTS, expected)
        self.assertEqual(hosts.PROGRAMS, {"astra": "codex", "neon": "agy", "opus": "claude"})
        self.assertEqual(hosts.MODELS["opus"], "claude-opus-5-5")
        self.assertEqual(set(hosts.MODELS), set(expected))
        specs = {s["sitter"]: s for _, s in runner.schedule(
            [self.work], list(expected), ["measurements"], "python", 1, 1, 1)}
        for sitter, effort in expected.items():
            self.assertEqual(specs[sitter]["model"], hosts.MODELS[sitter])
            self.assertEqual(specs[sitter]["effort"], effort)

    def test_sit_passes_login_and_prompt_stream_by_program(self):
        (self.out / "prompt.txt").write_bytes(b"prompt")
        shell, own = dict(HOME="fresh"), dict(HOME="signed in")
        for sitter, auth, prompt in (("astra", True, b"prompt"), ("neon", False, None),
                                     ("opus", False, b"prompt")):
            claude = hosts.PROGRAMS[sitter] == "claude"
            seen = {}

            @contextmanager
            def environment(work, host, *, auth=False):
                seen["auth"] = auth
                yield shell

            def command(sitter, work, host, prompt, settings=None):
                seen["settings"] = settings
                return ["sitter"]

            def launch(args, work, env, limit, stdout, stderr, stdin=None):
                seen["launched"] = env
                seen["prompt"] = stdin.read() if stdin else None
                return dict(exit_code=0, timeout=False, seconds=0.0)

            def read_events(events_path, work, root, sitter_name, env, hook_log=None):
                seen["audited"] = env
                seen["hook_log"] = hook_log
                return {}

            with (self.subTest(sitter=sitter),
                  mock.patch.object(hosts, "command", command),
                  mock.patch.object(hosts, "environment", environment),
                  mock.patch.object(hosts, "claude",
                                    return_value=(own, "settings", "record")) as private,
                  mock.patch.object(hosts, "launch", launch),
                  mock.patch.object(runner, "read_events", read_events)):
                runner.sit(self.out, self.work, self.host, sitter, 1)
                self.assertEqual(private.called, claude)
                # Only the program gets the sign-in. Its commands are audited with their own.
                self.assertEqual(seen, dict(
                    auth=auth, prompt=prompt, audited=shell,
                    launched=own if claude else shell,
                    settings="settings" if claude else None,
                    hook_log="record" if claude else None))

    def test_claude_keeps_its_sign_in_and_its_shell_gets_the_fresh_home(self):
        profile = dict(HOME="real-home", USERPROFILE="real-profile", APPDATA="real-roaming",
                       LOCALAPPDATA="real-local", CLAUDE_CONFIG_DIR="real-config",
                       XDG_CONFIG_HOME="real-xdg", EXTRA_PRIVATE="stays-out")
        for windows in (False, True):
            # The fresh home is this system's own. Only the Claude Code step changes with it.
            with (self.subTest(windows=windows),
                  hosts.environment(self.work, self.host) as env,
                  mock.patch.object(hosts, "WINDOWS", windows),
                  mock.patch.object(hosts, "program", return_value="codex"),
                  mock.patch.dict(os.environ, profile)):
                process, settings, record = hosts.claude(env, self.host)
                home = Path(env["HOME"])
                private = home / hosts.CLAUDE_PRIVATE
                self.assertEqual((settings, record),
                                 (private / "settings.json", private / "hook.jsonl"))
                for key in set(hosts.PROFILE) - {"HOME"}:
                    self.assertEqual(process[key], profile[key])
                self.assertEqual(process["HOME"], profile["USERPROFILE" if windows else "HOME"])
                self.assertNotIn("EXTRA_PRIVATE", process)
                temporary = {"TEMP", "TMP", "TMPDIR"}
                for key in set(env) - set(hosts.PROFILE) - temporary:
                    self.assertEqual(process[key], env[key])
                for key in temporary:
                    # The program is not sandboxed, so its files stay out of the workspace.
                    self.assertEqual((process[key], env[key]),
                                     (str(home / hosts.CLAUDE_TMP), str(self.work)))
                for key in ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "DISABLE_AUTOUPDATER",
                            "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS"):
                    self.assertEqual(process[key], "1")
                self.assertEqual(process["CLAUDE_CODE_TMPDIR"], str(home / hosts.CLAUDE_TMP))
                self.assertTrue((home / hosts.CLAUDE_TMP).is_dir())
                self.assertEqual(process.get("CLAUDE_CODE_USE_POWERSHELL_TOOL"),
                                 "1" if windows else None)
                for name in ("claude_hook.py", "claude_shell.py"):
                    self.assertEqual((private / name).read_bytes(), (hosts.HERE / name).read_bytes())
                self.assertEqual(json.loads(settings.read_bytes()), hosts.claude_settings(
                    self.host, private / "claude_hook.py", private / "shell.json", record))
                # The shell's file holds the fresh home alone, with nothing of the program's own.
                shell = (private / "shell.json").read_text(encoding="utf8")
                self.assertEqual(json.loads(shell), dict(env=env, sandbox=[
                    "codex", *(["-c", "windows.sandbox=mxc"] if windows else []),
                    "sandbox", "--permission-profile", ":workspace", "--"]))
                for value in profile.values():
                    self.assertNotIn(value, shell)
                self.assertNotIn("CLAUDE_CODE", shell)
                # The fresh home is allowed. The program's folders inside it are not.
                self.assertIsNotNone(events.local_path(str(home / "x"), self.work, self.host, env))
                for folder in (private, home / hosts.CLAUDE_TMP, home / ".claude"):
                    self.assertIsNone(events.local_path(str(folder / "x"), self.work, self.host, env))
                for cmd in (f"cat ~/{hosts.CLAUDE_PRIVATE}/shell.json", f"ls $HOME/{hosts.CLAUDE_TMP}",
                            "cat $CLAUDE_CONFIG_DIR/x"):
                    self.assertTrue(list(events.audit_command(cmd, self.work, self.host, env)), cmd)

    def test_claude_settings_and_rule_paths(self):
        self.assertEqual(hosts.rule_path(PureWindowsPath(r"D:\some\folder")), "//d/some/folder")
        self.assertEqual(hosts.rule_path(PureWindowsPath("C:\\Kit\\Dir\\")), "//c/Kit/Dir")
        self.assertEqual(hosts.rule_path(PurePosixPath("/opt/tools/python")), "//opt/tools/python")
        tools = self.out / "tools"
        for windows in (False, True):
            host = tools / "python" / ("Scripts" if windows else "bin")
            with self.subTest(windows=windows), mock.patch.object(hosts, "WINDOWS", windows):
                cfg = hosts.claude_settings(host, self.out / "hook.py",
                                            self.out / "shell.json", self.out / "hook.jsonl")
                pre = cfg["hooks"]["PreToolUse"]
                self.assertEqual(len(pre), 1)
                self.assertEqual(pre[0]["matcher"], "PowerShell|Bash")
                hook_cmd = pre[0]["hooks"][0]["command"]
                self.assertIn("-IS", hook_cmd)
                self.assertIn("hook.py", hook_cmd)
                self.assertIn("shell.json", hook_cmd)
                self.assertIn("hook.jsonl", hook_cmd)
                self.assertEqual(cfg["permissions"]["allow"], ["Read", "Glob", "Grep", "Edit", "Write"])
                reads = [tools / "python", *([tools / "runtime"] if windows else [])]
                expected_deny = [f"{t}({hosts.rule_path(p)}/**)" for p in reads for t in ("Edit", "Write")]
                self.assertEqual(cfg["permissions"]["deny"], expected_deny)

    def test_claude_hook(self):
        hook = hosts.HERE / "claude_hook.py"
        shell = hosts.HERE / "claude_shell.py"
        cfg = self.out / "shell.json"
        rec = self.out / "hook.jsonl"

        def run_hook(payload, extra_args=None):
            argv = [sys.executable, "-IS", str(hook), str(cfg), str(rec)]
            if extra_args is not None:
                argv = [sys.executable, "-IS", str(hook), *extra_args]
            raw = (payload if isinstance(payload, bytes)
                   else json.dumps(payload, ensure_ascii=False).encode("utf8"))
            return subprocess.run(argv, input=raw, capture_output=True)

        # PowerShell rewrite keeps other input fields and records model/effort/mode.
        r = run_hook(dict(tool_name="PowerShell", tool_use_id="toolu_1",
                          tool_input=dict(command="Write-Output 'hi'", description="greet", timeout=30),
                          model="claude-opus-5-5", effort=dict(level="xhigh"),
                          permission_mode="dontAsk"))
        self.assertEqual(r.returncode, 0, r.stderr)
        out = json.loads(r.stdout.decode("utf8"))["hookSpecificOutput"]
        self.assertEqual(out["permissionDecision"], "allow")
        updated = out["updatedInput"]
        self.assertEqual(updated["description"], "greet")
        self.assertEqual(updated["timeout"], 30)
        encoded = base64.b64encode(b"Write-Output 'hi'").decode("ascii")
        self.assertIn(encoded, updated["command"])
        self.assertIn(str(shell), updated["command"])
        self.assertTrue(updated["command"].endswith("; exit $LASTEXITCODE"))

        # Bash rewrite uses exec and shlex quoting.
        r = run_hook(dict(tool_name="Bash",
                          tool_input=dict(command="echo hi", description="posix"),
                          model="claude-opus-5-5", effort=dict(level="xhigh"),
                          permission_mode="dontAsk"))
        self.assertEqual(r.returncode, 0, r.stderr)
        bash_out = json.loads(r.stdout.decode("utf8"))["hookSpecificOutput"]
        self.assertEqual(bash_out["permissionDecision"], "allow")
        self.assertEqual(bash_out["updatedInput"]["description"], "posix")
        self.assertTrue(bash_out["updatedInput"]["command"].startswith("exec "))
        self.assertIn(base64.b64encode(b"echo hi").decode("ascii"), bash_out["updatedInput"]["command"])

        # Background call is refused.
        r = run_hook(dict(tool_name="PowerShell",
                          tool_input=dict(command="Start-Sleep 10", run_in_background=True),
                          model="claude-opus-5-5", effort=dict(level="xhigh"),
                          permission_mode="dontAsk"))
        self.assertEqual(r.returncode, 0, r.stderr)
        deny_out = json.loads(r.stdout.decode("utf8"))["hookSpecificOutput"]
        self.assertEqual(deny_out["permissionDecision"], "deny")
        self.assertNotIn("updatedInput", deny_out)

        records = [json.loads(line) for line in rec.read_text(encoding="utf8").splitlines()]
        self.assertEqual(len(records), 3)
        self.assertEqual(records[0], dict(model="claude-opus-5-5", effort="xhigh",
                                          permission_mode="dontAsk", tool_use_id="toolu_1"))

        # Bad input or missing args prints nothing to stdout and exits non-zero.
        for bad in (b"not json", b"[]", dict(tool_name="Read", tool_input=dict(file_path="a")),
                    dict(tool_name="PowerShell", tool_input=dict(description="no command")),
                    dict(tool_name="PowerShell", tool_input=dict(command=123))):
            with self.subTest(bad=bad):
                res = run_hook(bad)
                self.assertNotEqual(res.returncode, 0)
                self.assertEqual(res.stdout, b"")
        res = run_hook(b"{}", extra_args=[])
        self.assertNotEqual(res.returncode, 0)
        self.assertEqual(res.stdout, b"")

    def test_claude_hook_command_runs_with_odd_paths_and_characters(self):
        # Run what the hook writes through this system's real shell, never by reading it.
        odd = self.out / "it's here"
        odd.mkdir()
        wrapper = shutil.copyfile(hosts.HERE / "claude_shell.py", odd / "claude_shell.py")
        standin = odd / "stand in.py"
        standin.write_text("import json, sys\nprint(json.dumps(sys.argv[1:]))\nsys.exit(7)\n",
                           encoding="utf8")
        script = "Write-Output '90\u00b0 \u201cok\u201d'; echo \"it's\""
        tool, shell = (("PowerShell", ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command"])
                       if hosts.WINDOWS else ("Bash", ["/bin/sh", "-c"]))
        with hosts.environment(self.work, self.host) as env:
            cfg = odd / "shell.json"
            cfg.write_text(json.dumps(dict(sandbox=[sys.executable, str(standin), "--"], env=env)),
                           encoding="utf8")
            payload = dict(tool_name=tool, tool_input=dict(command=script))
            hook = subprocess.run(
                [sys.executable, "-IS", str(hosts.HERE / "claude_hook.py"), str(cfg),
                 str(odd / "hook.jsonl"), str(wrapper)],
                input=json.dumps(payload, ensure_ascii=False).encode("utf8"), capture_output=True)
            self.assertEqual(hook.returncode, 0, hook.stderr)
            command = json.loads(hook.stdout)["hookSpecificOutput"]["updatedInput"]["command"]
            ran = subprocess.run([*shell, command], cwd=self.work, capture_output=True)
        self.assertEqual(ran.returncode, 7, ran.stderr)
        inner = (["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script]
                 if hosts.WINDOWS else ["/bin/sh", "-c", script])
        self.assertEqual(json.loads(ran.stdout), ["--", *inner])

    def test_claude_shell_wrapper(self):
        wrapper = hosts.HERE / "claude_shell.py"
        standin = self.out / "fake_sandbox.py"
        standin.write_text(
            "import json, os, sys\n"
            "print(json.dumps(dict(argv=sys.argv[1:], cwd=os.getcwd(), "
            "stdin=sys.stdin.read(), env=dict(os.environ))))\n"
            "sys.exit(7)\n",
            encoding="utf8",
        )
        with hosts.environment(self.work, self.host) as plain_env:
            cfg = self.out / "shell.json"
            cfg.write_text(json.dumps(dict(sandbox=[sys.executable, str(standin), "--"],
                                           env=plain_env)), encoding="utf8")
            script = "Write-Output 'hello world'"
            encoded = base64.b64encode(script.encode("utf8")).decode("ascii")
            caller_env = dict(os.environ, CLAUDE_CONFIG_DIR="outside", EXTRA_PRIVATE="nope")
            r = subprocess.run([sys.executable, "-IS", str(wrapper), str(cfg), encoded],
                               cwd=self.work, env=caller_env, input=b"should not pass",
                               capture_output=True)
            self.assertEqual(r.returncode, 7)
            seen = json.loads(r.stdout.decode("utf8"))
            self.assertEqual(Path(seen["cwd"]).resolve(), self.work.resolve())
            self.assertEqual(seen["stdin"], "")
            expected_inner = (["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script]
                              if hosts.WINDOWS else ["/bin/sh", "-c", script])
            self.assertEqual(seen["argv"], ["--", *expected_inner])
            # The caller's own variables are absent; the fresh home's values are present.
            seen_keys = {k.upper() for k in seen["env"]}
            for forbidden in ("CLAUDE_CONFIG_DIR", "EXTRA_PRIVATE"):
                self.assertNotIn(forbidden, seen_keys)
            self.assertEqual(seen["env"]["HOME"], plain_env["HOME"])
            self.assertEqual(seen["env"]["MW_TRIAL_WORK"], plain_env["MW_TRIAL_WORK"])

            # A command that cannot start (too long, say) gets one plain line, not a traceback.
            cfg.write_text(json.dumps(dict(sandbox=[str(self.out / "no-such-program")],
                                           env=plain_env)), encoding="utf8")
            r = subprocess.run([sys.executable, "-IS", str(wrapper), str(cfg), encoded],
                               cwd=self.work, env=caller_env, capture_output=True)
            self.assertEqual((r.returncode, r.stdout), (126, b""))
            message = r.stderr.decode("utf8")
            self.assertIn(f"could not be started ({len(script)} characters)", message)
            self.assertNotIn("Traceback", message)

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
        with self.assertRaisesRegex(ValueError, "white space"):
            outside_repo(self.out / "two words" / "results")
        self.assertFalse((self.out / "two words").exists())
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

    def audit(self, command, env=None, work=None):
        review = {}
        breaches = list(events.audit_command(command, work or self.work, self.host, env,
                                             for_review=review))
        findings = list(review.values())
        self.assertTrue(all(f["command"] == command for f in findings))
        return breaches, [f["path"] for f in findings]

    def test_shell_word_and_network_command_boundaries(self):
        for mark in " \t\n;|&<>(){}\x60'\"":
            with self.subTest(mark=mark):
                self.assertTrue(self.audit(f"dir ..{mark}next")[0])
                self.assertIn("web or network command", self.audit(f"true{mark}scp remote local")[0])
        for command in ("cd ..&&ls", "ls ..>out", "&{Get-ChildItem ..}", "true&&wget missing",
                        "ok;git fetch", "(iwr site)", "echo \x60ssh box\x60"):
            with self.subTest(command=command):
                self.assertTrue(self.audit(command)[0])
        for command in ("cat /etc/passwd&&echo ok", "echo \x60cat /etc/passwd\x60",
                        "cat /etc/passwd<in", "type /etc/passwd|more"):
            with self.subTest(command=command), mock.patch.object(Path, "exists", return_value=True):
                breaches, _ = self.audit(command)
                self.assertEqual(breaches, ["command outside workspace, tools and fresh home: /etc/passwd"])

    def test_quoted_scripts_and_paths(self):
        work = Path(self.work.anchor) / "tmp/work"
        with mock.patch.object(Path, "exists", return_value=True):
            for command in ('"/bin/bash" -lc "/tmp/work/run.sh /etc/passwd"',
                            '"/bin/bash" -lc "/bin/cat /etc/passwd"',
                            f'"C:/sys/pwsh.exe" -Command "{self.host}/mw.exe /etc/passwd"',
                            f"sh -c '{work}/read /etc/passwd'"):
                with self.subTest(command=command):
                    self.assertIn("command outside workspace, tools and fresh home: /etc/passwd",
                                  self.audit(command, work=work)[0])
        # Only the full quoted spelling names a file. Only the short one does in the next case.
        short = Path(self.work.anchor) / self.out.name
        full = str(short) + " extra"
        for quote, existing in (("'", full), ('"', full), ("'", str(short))):
            with self.subTest(name=existing, quote=quote), mock.patch.object(
                    Path, "exists", autospec=True, side_effect=lambda p: p == Path(existing)):
                self.assertEqual(self.audit(f"cat {quote}{full}{quote}")[0],
                                 ["command outside workspace, tools and fresh home: " + existing])
        crafted = """type "/tmp/work/a-replace '/","/'/home/other/private" """
        self.assertIn("command outside workspace, tools and fresh home: /home/other/private",
                      self.audit(crafted, work=work)[0])

    def test_command_variable_expansion(self):
        outside = self.out / "elsewhere"
        outside.touch()
        env = dict(SystemDrive="C:", ComSpec=str(outside), ASSET_ROOT=str(self.work),
                   PROGRAM=str(outside), InputDir=str(self.work), PWD=str(outside))
        for command in ("ls $PWD", "type %InputDir%/file", "cat ${ASSET_ROOT}/asset",
                        "cat $env:ASSET_ROOT/mesh", "dir $NOT_SET", "echo $_ $r $_.Name",
                        "echo $part.Bounds $thing.ID %MISSING%"):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command, env), ([], []))
        for command in ("cat $PWD/../secret", r"type %SystemDrive%\Users\me\secret.txt",
                        "type %ComSpec%", "cat ${PROGRAM}", "ls $env:InputDir/../other",
                        "cat ../$file", "cat /home/$account", "type %ProgramData%/unknown"):
            with self.subTest(command=command):
                self.assertTrue(self.audit(command, env)[0])
        for name in ("$x/../secret", r"%NAME%\Users\me", "${unknown}/folder/file",
                     "$part.Path/data", r"$env:NOT_SET\..\file"):
            with self.subTest(name=name):
                self.assertEqual(self.audit("type " + name, env), ([], [name]))

    def test_code_forms_and_matching_replace_quotes(self):
        for command in (r"echo '\t' '\r' '\w?' '\D*'", "cmd.exe /c dir /b", "CMD /C echo",
                        r"""$a -replace "//",'\\'""", r"""$b -replace '/', "\""""):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command), ([], []))
        for command in ('''$s -replace '/","/"''', '''$s -replace "/","/' ''',
                        '''$s -replace '/","/' '''):
            with self.subTest(command=command):
                self.assertIn("/", self.audit(command)[1])

    def test_numeric_path_on_workspace_drive(self):
        work = self.work
        if hosts.WINDOWS:
            drive = "Z:" if Path.cwd().drive != "Z:" else "Y:"
            work = Path(drive + "/work")
        for path in ("/2", "/163", "/0.25"):
            for exists in (False, True):
                with self.subTest(path=path, exists=exists), mock.patch.object(
                        Path, "resolve", autospec=True, side_effect=lambda p: p), mock.patch.object(
                        Path, "exists", autospec=True, return_value=exists) as lookup:
                    breaches, review = self.audit("x " + path, work=work)
                    lookup.assert_called_once_with(Path(work.anchor) / path[1:])
                    self.assertEqual(bool(breaches), exists)
                    self.assertEqual(review, [])

    def test_escaped_quotes(self):
        for command in (r'''echo \"abc\"''', r"echo \'label\'", r'''emit(\"name\", \'field\')'''):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command), ([], []))

    def test_separator_sequences_without_names(self):
        for piece in ("//", "\\\\", "\\/", "/\\", "///", "\\/\\/", "\\\\\\"):
            with self.subTest(piece=piece):
                self.assertEqual(self.audit("echo " + piece), ([], []))

    def test_standard_stream_devices(self):
        with mock.patch.object(Path, "resolve", side_effect=AssertionError("device lookup")):
            for name in ("null", "stdin", "stdout", "stderr", "tty"):
                with self.subTest(name=name):
                    self.assertEqual(self.audit("program 2>/dev/" + name), ([], []))

    def test_unassigned_drive_and_code_labels(self):
        with mock.patch.object(events, "drive_exists", return_value=False):
            for piece in ("k:", "Y:member", "a:=5", "z:part/file"):
                with self.subTest(piece=piece):
                    self.assertEqual(self.audit("echo " + piece), ([], []))

    def test_bare_separators_for_review_without_lookup(self):
        with mock.patch.object(Path, "resolve", side_effect=AssertionError("root lookup")), \
             mock.patch.object(Path, "exists", side_effect=AssertionError("root stat")):
            for command, root in (("ls /", "/"), ("cd /; ls", "/"), ("dir \\", "\\"),
                                  ("type /|more", "/"), ("echo / && dir", "/")):
                with self.subTest(command=command):
                    self.assertEqual(self.audit(command), ([], [root]))

    def test_share_shapes_for_review_without_lookup(self):
        with mock.patch.object(Path, "resolve", side_effect=AssertionError("share lookup")), \
             mock.patch.object(Path, "exists", side_effect=AssertionError("share stat")):
            for value in (r"\\server\share\notes.txt", r"\\n", r"\\n\\t", r"/\\]", "//]",
                          r"\\node\folder\.ssh\key", "//other/share/../admin",
                          r"\/team\folder", r"/\machine/vol", "//other/data", r"\\?\X:\dir"):
                with self.subTest(value=value):
                    self.assertEqual(self.audit("type " + value), ([], [value]))
                    self.assertIsNone(events.local_path(value, self.work, self.host, None))
            self.assertEqual(self.audit(r"""python -c "print(r'[/\\]')" """), ([], [r"/\\]"]))
            for piece in (r"\\2", r"\/2", r"/\2"):
                with self.subTest(piece=piece):
                    self.assertEqual(self.audit("type " + piece), ([], [piece]))
            # Codex doubles each backslash inside double quotes and none inside single quotes.
            for wrapped in (r'"C:\\bin\\pwsh.exe" -Command "type \\\\other\\volume\\file"',
                            r""""C:\\bin\\pwsh.exe" -Command 'type \\other\volume\file'"""):
                with self.subTest(wrapped=wrapped):
                    self.assertEqual(self.audit(wrapped), ([], [r"\\other\volume\file"]))

    def test_assigned_drive_for_review_without_lookup(self):
        with mock.patch.object(events, "drive_exists", return_value=True), \
             mock.patch.object(Path, "resolve", side_effect=AssertionError("drive lookup")), \
             mock.patch.object(Path, "exists", side_effect=AssertionError("drive stat")):
            for piece in ("D:", "Q:report", "p:child/path", "Z:.."):
                with self.subTest(piece=piece):
                    self.assertEqual(self.audit("Get-ChildItem " + piece), ([], [piece]))
        if hosts.WINDOWS:
            self.assertTrue(events.drive_exists(self.work.drive[0]))
        else:
            self.assertFalse(events.drive_exists("C"))

    def test_allowed_locations_and_escapes(self):
        with hosts.environment(self.work, self.host) as env:
            for value in (self.work / "absent", self.host / "tool",
                          self.host.parent / "runtime/lib", Path(env["HOME"]) / "cache"):
                with self.subTest(value=value):
                    self.assertEqual(self.audit(f'cat "{value}"', env), ([], []))
            for command in ("cd ../absent", r"type .\dir\..\..\gone", "ls $PWD/a/b/../../../missing"):
                with self.subTest(command=command):
                    self.assertTrue(self.audit(command, env)[0])

    def test_protected_names_without_files(self):
        for value in ("%APPDATA%/logs", "$env:HOMEDRIVE",
                      "/root/no-file", "/tmp/no-file", "/data/.ssh/no-file", "/data/.aws/config"):
            with self.subTest(value=value):
                self.assertTrue(self.audit("cat " + value)[0])

    def test_tilde_before_a_name_is_for_review(self):
        for command, *pieces in (
                ("ls ~guest", "~guest"), ('python -c "print(~5)"', "~5"),
                ('echo "about ~3 cm"', "~3"), ("keep = ~mask", "~mask"),
                ("cat ~someone/config", "~someone/config"), (r"dir ~guest\notes", r"~guest\notes"),
                ("dir ~guest\\", "~guest\\"), ("ls ~guest/", "~guest/"),
                ('echo "~5 to ~10"', "~5", "~10"), ("""python -c "print('~3 mm/s')" """, "~3"),
                ('python -c "x = ~0; y = ~x/2"', "~0", "~x/2"), ("print('~~')", "~~")):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command), ([], pieces))

    def test_displayed_codex_command(self):
        shell = r'"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe" -Command '
        shown = '"a \\"b\\" c\\\\d \\$e"' + "'^f'"
        self.assertEqual(events.shown_argument(shown), 'a "b" c\\d $e^f')
        for text in ("plain", '"open', "'open", '"a" b', "'a' 'b'"):
            with self.subTest(text=text):
                self.assertIsNone(events.shown_argument(text))
        for body in (r'"Get-Content .\\..\\secret"', r'"type sub\\..\\..\\gone"',
                     r"'Get-Content brief.md; type ..\secret'",
                     r'"Get-Content .\\brief.md"' + "'; cat ../secret; echo ^'"):
            with self.subTest(body=body):
                self.assertTrue(self.audit(shell + body)[0])
        for body in ('"python -c \\"print(\'a\\\\nb\'.split(\'\\\\n\'), 7 // 2)\\""',
                     r'"Get-Content -LiteralPath .\\brief.md; Get-ChildItem -Force"',
                     r"'Get-Content -Raw model.mw; mw run model.mw --stats'"):
            with self.subTest(body=body):
                self.assertEqual(self.audit(shell + body), ([], []))

    def test_shell_only_at_the_start(self):
        with hosts.environment(self.work, self.host) as env:
            for command in ("cat ~/.codex/auth.json; echo /sh -c ok",
                            r"type ..\secret; C:\tools\bash -c ok"):
                with self.subTest(command=command):
                    self.assertTrue(self.audit(command, env)[0])

    def test_repeated_separators_dash_letters_and_commas(self):
        for command in ("cat .//../secret", r"type sub\\..\\..\gone", r"Get-Content -l:..\secret",
                        r"Get-ChildItem -l:C:\Users", r"Get-Content $PWD\brief.md,..\secret",
                        "Get-Content brief.md,../secret"):
            with self.subTest(command=command):
                self.assertTrue(self.audit(command)[0])
        self.assertEqual(self.audit("Select-Object Name,Length; print(a/b,c//d,[0,-1/2,0])"), ([], []))

    def test_a_root_with_one_dot_goes_to_review(self):
        for command, value in (("$g = \"c$y\" -replace '\\.','p'", "\\."), ("ls /.", "/.")):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command), ([], [value]))
        # A second dot is the parent folder as before.
        for command in (r"dir \..", "ls /..", r"type \.\..\secret"):
            with self.subTest(command=command):
                self.assertTrue(self.audit(command)[0])

    def test_two_dots_glued_between_a_pair_of_brackets_go_to_review(self):
        for command in ("$ring = $pts[($r*16)..($r*16+15)]", "(1)..(3) | ForEach-Object { $_ }",
                        '"{0,2}: rows (idx {1,3}..{2,3})" -f $r, $a, $b', "echo {1,2}..{3,4}"):
            with self.subTest(command=command):
                self.assertEqual(self.audit(command), ([], [".."]))
        # A space, a slash, one open side or two kinds of bracket keep it a path.
        for command in ("(cd ..)", "cd (pwd) ..", "ls $(pwd)/..", "Get-Content (..)", "ls {..}",
                        "cat (a)../(b)", "type ..(x)", "type (x)..", "cat (a)..{b}", "cat {a}..(b)",
                        "# rows in [4 .. 6]"):
            with self.subTest(command=command):
                self.assertTrue(self.audit(command)[0], command)

    def test_backslash_before_a_quote(self):
        with mock.patch.object(events, "drive_exists", return_value=True):
            for command, pieces in ((r'python -c "import os; print(os.listdir(\"/\"))"', ["/"]),
                                    (r'python -c "print(\"C:\")"', ["C:"]),
                                    (r'python -c "open(\"/dev/null\")"', []),
                                    (r"""python -c "print('a\\b'.split('\\'))" """, [])):
                with self.subTest(command=command):
                    self.assertEqual(self.audit(command), ([], pieces))

    def test_quoted_sentence_after_a_variable(self):
        with hosts.environment(self.work, self.host) as env:
            for command in ('echo "$HOME ok"', 'echo "$env:TEMP ok"', 'echo "%USERPROFILE% is home"'):
                with self.subTest(command=command):
                    self.assertEqual(self.audit(command, env)[0], [])

    def test_integer_division_after_a_bracket(self):
        for piece in ("//2", "//16", "//0.5"):
            for exists in (False, True):
                with self.subTest(piece=piece, exists=exists), mock.patch.object(
                        Path, "resolve", autospec=True, side_effect=lambda p: p), mock.patch.object(
                        Path, "exists", autospec=True, return_value=exists):
                    breaches, review = self.audit(f"print(len(x){piece})")
                    self.assertEqual(breaches, [])
                    self.assertEqual(review, [piece] if exists else [])

    def test_native_files_and_roots(self):
        if hosts.WINDOWS:
            self.assertTrue(self.audit("Get-ChildItem " + self.work.anchor)[0])
            system = Path(os.environ["SystemRoot"]) / "win.ini"
            if system.exists():
                self.assertTrue(self.audit(f'''python -c "print(open({str(system)!r}).read()[:20])"''')[0])
                absolute = "/" + system.relative_to(system.anchor).as_posix()
                self.assertTrue(self.audit(f'''python -c "print(open('{absolute}').read()[:20])"''',
                                           work=system.parent / "work")[0])
        else:
            for name in ("/etc/passwd", "/etc/hostname"):
                if Path(name).exists():
                    self.assertTrue(self.audit("cat " + name)[0])

    def test_foreign_windows_paths_without_lookup(self):
        with mock.patch.object(events, "os", name="posix") as platform, \
             mock.patch.object(Path, "resolve", side_effect=AssertionError("foreign lookup")):
            platform.name = "posix"
            for value in ("C:\\", r"X:\folder\model", "A:/parts/mesh"):
                self.assertEqual(self.audit("dir " + value), ([], [value]))
            for value in (r"Y:\Users\other\missing", "K:/ProgramData/private", "P:/tmp/new"):
                self.assertTrue(self.audit("dir " + value)[0])

    def test_save_after_failure_and_stale_temporary_file(self):
        path = self.out / "trials/test/trial.json"
        path.parent.mkdir(parents=True)
        trial = dict(status="complete", breaches=[])
        with mock.patch.object(Path, "replace", side_effect=OSError("write failed")):
            with self.assertRaisesRegex(OSError, "write failed"):
                runner.save_trial(path, trial)
        self.assertEqual(list(path.parent.iterdir()), [])
        stale = path.with_suffix(".tmp")
        stale.write_text("old partial write")
        runner.save_trial(path, trial)
        self.assertTrue(stale.is_file())
        self.assertEqual(json.loads(path.read_bytes()), trial)
        runner.invalidate(self.out, "test", "confirmed")
        self.assertEqual(json.loads(path.read_bytes())["status"], "invalid")
        self.assertEqual(stale.read_text(), "old partial write")

    def test_sheet_output_flag_forms(self):
        with mock.patch.dict(os.environ, MW_TRIAL_WORK=str(self.work)), \
             mock.patch.object(observe, "peak", return_value=10), \
             mock.patch.object(observe.subprocess, "Popen") as launch:
            launch.return_value.__enter__.return_value.wait.return_value = 0
            for name, equals in (("one.png", False), ("two=image.png", True)):
                path = self.work / name
                path.write_bytes(name.encode())
                args = ["--to=" + str(path)] if equals else ["--to", str(path)]
                self.assertEqual(observe.commands(["sheet", "revision", *args]), 0)
                self.assertEqual(launch.call_args.args[0][1:], ["sheet", "revision", "--to", str(path)])
        log = self.work / ".mw-events"
        self.assertEqual({json.loads(f.read_bytes()).get("path") for f in log.glob("*.json")},
                         {str(self.work / "one.png"), str(self.work / "two=image.png")})
        data = events.metrics(log, [], 2, self.work)
        self.assertEqual(data["sheet_count"], 2)
        self.assertEqual({(log / s["copy"]).read_bytes() for s in data["sheets"]},
                         {b"one.png", b"two=image.png"})

    def test_a_withheld_command_is_told_and_recorded(self):
        with mock.patch.dict(os.environ, MW_TRIAL_WORK=str(self.work)), \
             mock.patch.object(observe, "peak", return_value=10), \
             mock.patch.object(observe.subprocess, "Popen") as launch, \
             redirect_stderr(io.StringIO()) as told:
            launch.return_value.__enter__.return_value.wait.return_value = 0
            self.assertEqual(observe.commands(["run", "model.mw"]), 0)
            for action in observe.WITHHELD:
                self.assertEqual(observe.commands([action, "anything"]), 2)
            self.assertEqual(launch.call_count, 1)
        lines = told.getvalue().splitlines()
        self.assertEqual(len(lines), len(observe.WITHHELD))
        self.assertEqual(lines[0], "mw request is not available in a trial. "
                                   "Use the named commands, such as mw run <file>.")
        # Read as a sandbox refusal, these words would fail the sitting.
        self.assertIsNone(events.DENIED.search(told.getvalue()))
        data = events.metrics(self.work / ".mw-events", [], 2, self.work)
        self.assertEqual(data["breaches"], [])
        self.assertEqual(sorted(data["withheld"]), sorted(observe.WITHHELD))
        self.assertEqual((data["runs"], data["failed_runs"], data["peak_bytes"]), (1, 0, 10))
        self.assertEqual([(call["action"], call["wrapper"]) for call in data["engine_calls"]],
                         [("run", observe.VERSION)])

    def test_a_delivery_behind_only_withheld_calls_has_no_engine_call(self):
        with mock.patch.dict(os.environ, MW_TRIAL_WORK=str(self.work)), \
             redirect_stderr(io.StringIO()):
            self.assertEqual(observe.commands(["request"]), 2)
        (self.work / "delivery.glb").write_bytes(b"copied from somewhere")
        data = self.read()
        runner.collect(self.work, self.out, data, "model.mw", "delivery.glb", 2)
        self.assertEqual((data["withheld"], data["engine_calls"], data["peak_bytes"]),
                         (["request"], [], None))
        self.assertIn("delivery without observable engine calls", data["audit"])
        self.assertEqual(data["breaches"], [])

    def test_a_withheld_python_call_raises_and_is_recorded(self):
        sent = []
        engine = types.SimpleNamespace(request=lambda engine, action, **fields: sent.append(action))
        package = types.ModuleType("matterwright")
        package._engine, package._model = engine, types.SimpleNamespace(request=None)
        with mock.patch.dict(sys.modules, matterwright=package), \
             mock.patch.dict(os.environ, MW_TRIAL_WORK=str(self.work)), \
             mock.patch.object(observe, "peak", return_value=10):
            observe.instrument()
            engine.request(None, "run")
            for action in ("review", "pins"):
                with self.assertRaises(RuntimeError) as told:
                    package._model.request(None, action)
                self.assertEqual(str(told.exception), action + " is not available in a trial.")
                self.assertIsNone(events.DENIED.search(str(told.exception)))
        self.assertEqual(sent, ["run"])
        data = events.metrics(self.work / ".mw-events", [], 2, self.work)
        self.assertEqual((data["breaches"], sorted(data["withheld"])), ([], ["pins", "review"]))
        self.assertEqual((data["runs"], data["failed_runs"], data["peak_bytes"]), (1, 0, 10))
        self.assertEqual([(call["action"], call["wrapper"]) for call in data["engine_calls"]],
                         [("run", observe.VERSION)])

    def test_the_runner_imports_the_wrapper_without_starting_the_hook(self):
        code = "import sys; from eval.trials import events; print('matterwright' in sys.modules)"
        env = dict(os.environ, MW_TRIAL_WORK=str(self.out))
        self.assertEqual(hosts.output(sys.executable, "-c", code, env=env, cwd=hosts.ROOT), "False")

    def test_a_call_that_an_earlier_wrapper_ran_is_a_breach(self):
        self.work.mkdir(exist_ok=True)
        (self.work / "1.json").write_text(json.dumps(dict(action="request", ok=True, peak_bytes=5)))
        data = events.metrics(self.work, [], 2)
        self.assertEqual(data["breaches"], ["unmetered or interactive interface: request"])
        self.assertEqual(data["withheld"], [])

    def test_summary_names_withheld_calls_and_counts_the_trial(self):
        source = f"from pathlib import Path\nPath('delivery.glb').write_bytes({scene(A=box())!r})"
        path, trial = self.simulate(f"""
from pathlib import Path
Path("model.py").write_text({source!r})
print('{{"event":"init","init":{{"model":"gemini-4-neon-xhigh","permission_mode":"proceed-in-sandbox"}}}}')
print('{{"event":"result","result":{{"status":"SUCCESS"}}}}')
""")
        self.assertEqual(trial["status"], "complete")
        trial["phases"]["initial"]["withheld"] = ["request", "request"]
        runner.save_trial(path, trial)
        folder = path.parent.parent / "other"
        folder.mkdir()
        (folder / "trial.json").write_text(json.dumps(dict(
            status="invalid", breaches=["other"],
            phases=dict(initial=dict(withheld=["pins"]), revision=dict(withheld=[]), extra={}))))
        with redirect_stdout(io.StringIO()) as output:
            summary.show(self.out)
        lines = output.getvalue().splitlines()
        self.assertEqual([line for line in lines if line.startswith("WITHHELD")],
                         ["\t".join(["WITHHELD", str(path), "initial", "request", "request"]),
                          "\t".join(["WITHHELD", str(folder / "trial.json"), "initial", "pins"])])
        # The trial with withheld calls is complete, so the tables hold it.
        self.assertTrue(any(line.startswith("phase\tcondition") for line in lines))

    @mock.patch.object(Path, "exists", return_value=False)
    def test_ordinary_shell_and_python(self, _exists):
        with hosts.environment(self.work, self.host) as env:
            for cmd in (r"'\n'", r"r'\s+'", "(a+b)/c", "a /2", "cmd.exe /c dir", "dir /b",
                        "cat sub/../brief.md", "echo $env:TEMP", "ls $env:TEMP/brief.md",
                        "index={v:i for i,v in seq}", "cat $TMPDIR/brief.md"):
                with self.subTest(cmd=cmd):
                    self.assertEqual(list(events.audit_command(cmd, self.work, self.host, env)), [])

    @mock.patch.object(Path, "exists", return_value=False)
    def test_code_and_switches_do_not_end_a_trial(self, _exists):
        commands = (
            r'''python -c "import os; print(os.getcwd().replace('\\', '/'))"''',
            r'''python -c "print(7 // 2, 7 / 2)"''',
            r'''python -c "print('a//b'.split('//'))"''',
            r'''python -c "print('\\'.join(['a','b']))"''',
            r'''python -c "print(r'\d+\.\d+', '\\n')"''',
            r'''python -c "print('\\n\\t')"''',
            r'''python -c "print('<part name=\"a\"/>')"''',
            r'''python -c "import json; print(json.load(open(\"m.json\"))[\"parts\"])"''',
            r'''python -c "print('/'.join(['x', 'y']))"''',
            r'''python -c "print(r'^/|/$')"''',
            r'''python -c "f = lambda x: x*2; print(f(3))"''',
            r'''python -c "x = 3\nif x: print(x)"''',
            r'''python -c "t: float = 2.0; print(t)"''',
            r'''python -c "print(sum(v)/len(v) if (v:=[1,2]) else 0)"''',
            r'''python -c "print('C:' + 'x')"''',
            r'''python model.py 2>/dev/null''',
            r'''python model.py > /dev/null 2>&1''',
            "mw ops", "mw run model.mw --stats", "mw describe 1234 --part shell",
            "mw sheet 1234 --to=preview.png", "python model.py", "python -B ./model.py",
            "python -c \"print(42)\"", "Get-ChildItem -Force", r"Get-ChildItem .\draft",
            "Get-Content guide.md", "Get-Content -Raw ./.mw-events/log",
            "Copy-Item delivery.glb revised.glb", r"Copy-Item .\model.mw .\draft\copy.mw",
            "Remove-Item draft/old.mw", "Remove-Item -LiteralPath preview.png", "mw check 1234",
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
                            "cd ..; ls", f'type "{outside}"',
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
                        "cat ~/.codex/gone"):
            with self.subTest(command=command):
                self.assertTrue(list(events.audit_command(command, root / "work", self.host, env)))

    def test_outside_path_spellings(self):
        outside = self.out / "private"
        outside.write_text("outside")
        for cmd in ("ls ~", "(cd ..)", "ls ..|head",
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
        (sub / "CLAUDE.md").touch()
        (sub / "CLAUDE.local.md").touch()
        (sub / ".mcp.json").touch()
        for name in (".agents", ".codex", ".gemini", ".agent", ".claude"):
            (sub / name).mkdir()
        data = self.read()
        runner.collect(self.work, self.out, data, "model.py", "delivery.glb", 2)
        for name in ("AGENTS.override.md", "CLAUDE.md", "CLAUDE.local.md", ".mcp.json",
                     ".agents", ".codex", ".gemini", ".agent", ".claude"):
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

    def simulate(self, code, seconds=10, sitter="neon"):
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
        standin = self.out / "standin.py"
        standin.write_text(code)
        _, spec = next(runner.schedule([task], [sitter], ["measurements"], "python", 1, 1, 1))
        with (mock.patch.object(hosts, "program", return_value=sys.executable),
              mock.patch.object(hosts, "command", return_value=[sys.executable, standin]) as command,
              mock.patch.object(hosts, "sandbox", side_effect=lambda a=(): [sys.executable, *a[-1:]])):
            path, record = runner.run_trial(self.out, task, spec, seconds)
            self.sittings = command.call_count
        self.assertEqual(json.loads(path.read_bytes()), record)
        return path, record

    def test_opus_trial_end_to_end_records_claude_version_and_effort(self):
        known = scene(A=box())
        path, trial = self.simulate(f"""
import json, os, sys
from pathlib import Path
prompt = sys.stdin.read()
assert "test guide" in prompt
assert os.path.expanduser("~") == {os.path.expanduser("~")!r}  # the program keeps its sign-in
home = Path(os.environ["CLAUDE_CODE_TMPDIR"]).parent
private = home / {hosts.CLAUDE_PRIVATE!r}
assert (private / "settings.json").is_file()
shell = json.loads((private / "shell.json").read_bytes())["env"]
assert shell["HOME"] == str(home) != os.path.expanduser("~")  # its shell does not
edit = Path("revision.md").exists()
if not edit:
    (private / "hook.jsonl").write_text(
        json.dumps(dict(model={hosts.MODELS['opus']!r}, effort="xhigh", permission_mode="dontAsk")) + "\\n",
        encoding="utf8")
output = "revised.glb" if edit else "delivery.glb"
known = {known!r}
Path("model.py").write_text(f"from pathlib import Path\\nPath({{output!r}}).write_bytes({{known!r}})")
Path(output).write_bytes(known)
Path(".mw-events").mkdir()
Path(".mw-events/1.json").write_text(json.dumps(dict(action="run", ok=True, peak_bytes=30)))
print(json.dumps(dict(type="system", subtype="init", model={hosts.MODELS['opus']!r},
                      permissionMode="dontAsk", mcp_servers=[], tools=list({list(hosts.claude_tools())!r}))))
print(json.dumps(dict(type="assistant", message=dict(
    id="m1", model={hosts.MODELS['opus']!r}, content=[dict(type="text", text="done")],
    usage=dict(input_tokens=10, cache_creation_input_tokens=100, cache_read_input_tokens=500, output_tokens=20)))))
print(json.dumps(dict(type="result", subtype="success", is_error=False,
    usage=dict(input_tokens=10, cache_creation_input_tokens=100, cache_read_input_tokens=500,
               output_tokens=20, output_tokens_details=dict(thinking_tokens=7)),
    modelUsage={{"claude-opus-5-5": dict(inputTokens=10, outputTokens=20)}},
    permission_denials=[])))
""", sitter="opus")
        self.assertEqual(trial["status"], "complete", (trial["breaches"], trial["errors"]))
        self.assertEqual(self.sittings, 2)
        self.assertEqual(trial["sitter"], "opus")
        self.assertEqual(trial["model"], "claude-opus-5-5")
        self.assertEqual(trial["effort"], "xhigh")
        self.assertIn("claude", trial["programs"])
        self.assertIn("codex", trial["programs"])
        self.assertNotIn("agy", trial["programs"])
        first, revision = trial["phases"]["initial"], trial["phases"]["revision"]
        self.assertTrue(first["verified"])
        self.assertTrue(revision["verified"])
        self.assertEqual(first["effort_reported"], "xhigh")
        self.assertNotIn("effort_reported", first["missing"])
        # Revision wrote no hook record, so effort_reported goes into missing without breaching.
        self.assertIsNone(revision["effort_reported"])
        self.assertIn("effort_reported", revision["missing"])
        self.assertEqual(first["tokens"]["input_uncached"], 110)
        self.assertEqual(first["tokens"]["input_cached"], 500)
        self.assertEqual(first["tokens"]["output"], 20)
        self.assertEqual(first["tokens"]["reasoning"], 7)
        self.assertEqual(first["tokens"]["total"], 630)
        self.assertEqual(first["for_review"], [])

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

        # A reviewer's own finding is no reading of command text. It cannot be cleared.
        with self.assertRaisesRegex(ValueError, "--finding"):
            cli("clear", "--trial", name, "--finding", "found by review: " + reason,
                "--reason", "second thoughts")
        self.assertEqual(json.loads(path.read_bytes())["breaches"], ["found by review: " + reason])

    def test_a_finding_read_from_text_does_not_end_a_trial(self):
        sitting = f"""
import json
from pathlib import Path
edit = Path("revision.md").exists()
Path("revised.glb" if edit else "delivery.glb").write_bytes({scene(A=box())!r})
Path(".mw-events").mkdir()
Path(".mw-events/1.json").write_text(json.dumps(dict(action="run", ok=True)))
print(json.dumps(dict(event="init", init=dict(model={hosts.MODELS['neon']!r}, permission_mode="proceed-in-sandbox"))))
if not edit:
    COMMAND
print(json.dumps(dict(event="step_update", step_update=dict(
    tool_name="run_command", state="DONE",
    tool_info=dict(parameters=dict(CommandLine="echo curl is absent, rows 4 .. 6"))))))
print(json.dumps(dict(event="result", result=dict(status="SUCCESS"))))
"""
        # The first sitting printed two dots and the name of a network program. Both are
        # readings of text, so the trial still runs its revision.
        path, trial = self.simulate(sitting.replace("COMMAND", "pass"))
        name = path.parent.name
        outside = "command outside workspace, tools and fresh home: .."
        network = "web or network command"
        found = [f"{phase}: {finding}" for phase in ("initial", "revision")
                 for finding in (network, outside)]
        self.assertEqual((trial["status"], self.sittings, trial["breaches"]), ("invalid", 2, found))
        self.assertTrue(trial["phases"]["revision"]["delivery"]["accepted"])

        def cli(*args):
            argv = ["eval.trials", *args, "--out", str(self.out)]
            with mock.patch.object(sys, "argv", argv), redirect_stdout(io.StringIO()) as output:
                self.assertEqual(main(), 0)
            return output.getvalue()

        for wrong in (outside, found[0] + "."):
            with self.assertRaisesRegex(ValueError, "--finding"):
                cli("clear", "--trial", name, "--finding", wrong, "--reason", "printed text")
        with self.assertRaisesRegex(ValueError, "--reason"):
            cli("clear", "--trial", name, "--finding", found[0], "--reason", " ")
        self.assertNotIn("phase\tcondition", cli("summary"))
        start = datetime.now(timezone.utc)
        for left, finding in zip((3, 2, 1, 0), found):
            self.assertEqual(cli("clear", "--trial", name, "--finding", finding,
                                 "--reason", "printed\ttext"),
                             f"{path} {'invalid' if left else 'complete'}\n")
            self.assertEqual(json.loads(path.read_bytes())["breaches"], found[len(found) - left:])
        saved = json.loads(path.read_bytes())
        notes = saved.pop("cleared")
        self.assertEqual([(note["finding"], note["reason"]) for note in notes],
                         [(finding, "printed\ttext") for finding in found])
        self.assertTrue(all(start <= datetime.fromisoformat(note["at"]) for note in notes))
        self.assertEqual(saved, dict(trial, status="complete", breaches=[]))
        report = cli("summary")
        self.assertIn(f"CLEARED\t{path}\t{found[0]}\tprinted text\n", report)
        self.assertIn("phase\tcondition", report)
        with self.assertRaisesRegex(ValueError, "--finding"):
            cli("clear", "--trial", name, "--finding", found[0], "--reason", "twice")
        # A changed input is a fact, not a reading. It ends the trial as before.
        shutil.rmtree(path.parent.parent.parent / "measured-test")
        shutil.rmtree(path.parent)
        path, trial = self.simulate(sitting.replace("COMMAND", 'Path("brief.md").write_text("mine")'))
        self.assertEqual((trial["status"], self.sittings), ("invalid", 1))
        self.assertEqual(trial["breaches"], [*found[:2], "initial: changed supplied input: brief.md"])
        self.assertNotIn("revision", trial["phases"])

    def test_clear_takes_only_text_findings_of_a_finished_invalid_trial(self):
        for breach, text in (("initial: web or network command", True),
                             ("revision: command outside workspace, tools and fresh home: ..", True),
                             ("initial: web or network commands", False),
                             ("initial: read_file outside workspace and tools: /x", False),
                             ("initial: changed supplied input: brief.md", False),
                             ("found by review: web or network command", False),
                             ("web or network command", False), ("", False)):
            with self.subTest(breach=breach):
                self.assertEqual(runner.from_text(breach), text)
        folder = self.out / "trials" / "one"
        folder.mkdir(parents=True)
        path = folder / "trial.json"
        a, b = "initial: web or network command", "initial: changed supplied input: brief.md"
        done = dict(initial=dict(verified=True), revision=dict(verified=False, ran=False))

        def record(**changes):
            trial = dict(dict(status="invalid", breaches=[a], errors=[], phases=done), **changes)
            path.write_text(json.dumps(trial))
            return trial

        # Something else is still wrong: the finding goes, the trial stays out.
        for changes in (dict(breaches=[a, b]), dict(errors=[dict(kind="runner")])):
            with self.subTest(changes=changes):
                trial = record(**changes)
                self.assertEqual(runner.clear(self.out, "one", a, "misread"), (path, "invalid"))
                saved = json.loads(path.read_bytes())
                self.assertEqual((saved["breaches"], saved["cleared"][0]["finding"]),
                                 (trial["breaches"][1:], a))
        record()
        self.assertEqual(runner.clear(self.out, "one", a, "misread"), (path, "complete"))
        # Refused, and the record is left as it was: a fact, a complete trial, an unfinished one.
        for changes, finding, message in (
                (dict(breaches=[a, b]), b, "--finding"),
                (dict(status="complete"), a, "--finding"),
                (dict(phases=dict(initial=done["initial"])), a, "did not finish"),
                (dict(phases=dict(done, revision=dict(started="now"))), a, "did not finish")):
            with self.subTest(changes=changes):
                trial = record(**changes)
                with self.assertRaisesRegex(ValueError, message):
                    runner.clear(self.out, "one", finding, "misread")
                self.assertEqual(json.loads(path.read_bytes()), trial)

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
