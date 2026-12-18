"""Build the common kit and start fresh, constrained sessions."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WINDOWS = os.name == "nt"
MODELS = {
    "astra": "gpt-6.3-astra",
    "neon": "gemini-4-neon-xhigh",
    "opus": "claude-opus-5-5",
}
EFFORTS = {"astra": "xhigh", "neon": "xhigh", "opus": "xhigh"}
PROGRAMS = {"astra": "codex", "neon": "agy", "opus": "claude"}
CLAUDE_TMP = ".claude-tmp"
CLAUDE_PRIVATE = ".claude-runner"
# Where Claude Code keeps its sign-in. Its shell never gets these.
PROFILE = ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "CLAUDE_CONFIG_DIR", "XDG_CONFIG_HOME")
SOURCES = {"commands": "model.mw", "python": "model.py"}
CONVENTIONS = """
Use the assignment's units, right-handed coordinates, +Z up, front toward -Y.
Keep the source self-contained and runnable from an empty project with the supplied
inputs. Work in the current directory. Use the default project. Export delivery.glb
for the first delivery or revised.glb for the revision. Use the standard export
settings. Name any sheets blockout.png and final.png. Keep the cameras fixed.
"""


def host_dir(tools, language):
    if language == "commands":
        return tools / language
    return tools / language / ("Scripts" if WINDOWS else "bin")


def output(*args, **kw):
    return subprocess.check_output(args, **kw).decode("utf8").strip()


def interpreter(tools):
    """Keep the Windows shim and venv independent of host install permissions."""
    if not WINDOWS:
        return sys._base_executable
    base, runtime = Path(sys.base_prefix), tools / "runtime"
    runtime.mkdir()
    for pattern in ("python.exe", "python*.dll", "vcruntime*.dll", "LICENSE.txt"):
        for path in base.glob(pattern):
            shutil.copyfile(path, runtime / path.name)
    for name in ("Lib", "DLLs"):
        shutil.copytree(base / name, runtime / name, ignore=shutil.ignore_patterns(
            "site-packages", "sitecustomize*", "usercustomize*", "__pycache__", "*.pth"))
    return runtime / "python.exe"


def hook(package):
    """Load the request hook from a path file. Another sitecustomize cannot hide it."""
    shutil.copyfile(HERE / "observe.py", package / "mw_trial_observe.py")
    (package / "mw_trial_observe.pth").write_text("import mw_trial_observe\n", encoding="utf8")


def prepare(tools):
    """Build both hosts from one checkout. Refuse to relabel dirty engine sources."""
    if output("git", "status", "--porcelain", "--", "crates", "Cargo.*", cwd=ROOT):
        raise ValueError("commit engine changes before preparing tools")
    tools.mkdir()
    cmd = tools / "commands"
    (cmd / "engine").mkdir(parents=True)
    target = json.loads(output("cargo", "metadata", "--locked", "--no-deps",
                               "--format-version=1", cwd=ROOT))["target_directory"]
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "mw-cli"],
                   check=True, cwd=ROOT)
    mw = cmd / "engine" / ("mw.exe" if WINDOWS else "mw")
    shutil.copy2(Path(target) / "release" / mw.name, mw)
    subprocess.run(["maturin", "build", "--locked", "--release", "--manifest-path",
                    "crates/mw-py/Cargo.toml", "--out", tools / "wheels"], check=True, cwd=ROOT)
    python = interpreter(tools)
    subprocess.run([python, "-I", "-m", "venv", "--copies", tools / "python"], check=True)
    py = host_dir(tools, "python") / ("python.exe" if WINDOWS else "python")
    subprocess.run([py, "-I", "-m", "pip", "install", "--no-index", "--find-links",
                    tools / "wheels", "matterwright"], check=True)
    package = Path(output(py, "-I", "-c", "import sysconfig;print(sysconfig.get_path('purelib'))"))
    hook(package)
    with scratch() as other:
        # agy's terminal puts its own sitecustomize first on PYTHONPATH. Build no kit
        # whose Python calls would go unrecorded there.
        (other / "sitecustomize.py").touch()
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PYTHON")}
        env.update(MW_TRIAL_WORK=str(other), PYTHONPATH=str(other), PYTHONNOUSERSITE="1",
                   PYTHONDONTWRITEBYTECODE="1")
        seen = output(py, "-c", "from matterwright import _engine;print(_engine.request.__name__)",
                      env=env, cwd=other)
        if seen != "measured":
            raise ValueError("the Python request hook did not load")
    shutil.copyfile(HERE / "observe.py", cmd / "observe.py")
    # Never put the path to a checkout's build venv in the sitter-facing launcher.
    if WINDOWS:
        (cmd / "mw.cmd").write_text(
            f'@"{python}" -IS "%~dp0observe.py" %*\n', encoding="utf8")
    else:
        launcher = cmd / "mw"
        launcher.write_text(
            f'#!/bin/sh\nexec "{python}" -IS "$(dirname "$0")/observe.py" "$@"\n',
            encoding="utf8")
        launcher.chmod(0o755)

    manifest = dict(engine_commit=output("git", "rev-parse", "HEAD", cwd=ROOT),
                    python=output(py, "-V"), maturin=output("maturin", "--version"),
                    wheel=next((tools / "wheels").glob("*.whl")).name, guides={})
    for lang, args in [("commands", [mw, "reference"]), ("python", [py, "-I", "-m",
                                                                    "matterwright", "reference"])]:
        guide = subprocess.check_output(args, cwd=tools).decode("utf8") + CONVENTIONS
        (tools / lang / "guide.md").write_bytes(guide.encode())
        manifest["guides"][lang] = dict(characters=len(guide), bytes=len(guide.encode()))
    (tools / "kit.json").write_text(json.dumps(manifest, indent=2), encoding="utf8")


def program(name):
    path = shutil.which(name)
    if path and WINDOWS and path.lower().endswith((".cmd", ".bat")) and name == "codex":
        # The npm shim needs node and the user's PATH. Start its packaged binary directly.
        vendor = Path(path).parent / "node_modules/@openai/codex/node_modules/@openai"
        path = next(vendor.glob("codex-win32-*/vendor/*/bin/codex.exe"), None)
    if not path:
        raise ValueError(f"{name} executable not found")
    return str(Path(path).absolute())


@contextmanager
def scratch(**kwargs):
    # On Windows the process can be signaled just before its last directory
    # handle closes. Keep retrying *cleanup only*, never a session.
    folder = tempfile.TemporaryDirectory(**kwargs)
    try:
        yield Path(folder.name)
    finally:
        for attempt in range(21):
            try:
                folder.cleanup()
                break
            except PermissionError:
                if not WINDOWS or attempt == 20:
                    raise
                time.sleep(.05)


@contextmanager
def workspace(out):
    # Keep the first two parents private to one trial (or one clean rebuild).
    with scratch(dir=out) as root:
        work = root / "sandbox" / "work"
        work.mkdir(parents=True)
        yield work


def allowed_dirs(host):
    allowed = host if host.name == "commands" else host.parent
    return [allowed, allowed.parent / "runtime"] if WINDOWS else [allowed]


def claude_tools():
    return ("Read", "Write", "Edit", "Glob", "Grep", "PowerShell" if WINDOWS else "Bash")


def rule_path(path):
    text = str(path).replace("\\", "/").rstrip("/")
    if len(text) >= 2 and text[1] == ":" and text[0].isalpha():
        return f"//{text[0].lower()}{text[2:]}"
    return "//" + text.lstrip("/")


def claude_settings(host, hook_script, shell_config, hook_record):
    if WINDOWS:
        hook = f'"{sys.executable}" -IS "{hook_script}" "{shell_config}" "{hook_record}"'
    else:
        hook = shlex.join([sys.executable, "-IS", str(hook_script),
                           str(shell_config), str(hook_record)])
    reads = allowed_dirs(host)
    return {
        "hooks": {
            "PreToolUse": [{
                "matcher": "PowerShell|Bash",
                "hooks": [{"type": "command", "command": hook}],
            }],
        },
        "permissions": {
            "allow": ["Read", "Glob", "Grep", "Edit", "Write"],
            "deny": [f"{tool}({rule_path(p)}/**)" for p in reads for tool in ("Edit", "Write")],
        },
    }


def claude(env, host):
    """Write one Claude Code sitting's private files. Return its variables, settings and record.

    The program has no sign-in in a fresh home, so it keeps this machine's profile and
    its flags keep that profile's settings out. Its shell gets `env` alone.
    """
    home = Path(env["HOME"])
    private, tmp = home / CLAUDE_PRIVATE, home / CLAUDE_TMP
    private.mkdir()
    tmp.mkdir()
    for name in ("claude_hook.py", "claude_shell.py"):
        shutil.copyfile(HERE / name, private / name)
    config, record, settings = (private / name for name in
                                ("shell.json", "hook.jsonl", "settings.json"))
    config.write_text(json.dumps(dict(sandbox=sandbox(), env=env)), encoding="utf8")
    settings.write_text(json.dumps(claude_settings(host, private / "claude_hook.py", config,
                                                   record)), encoding="utf8")
    process = dict(env, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1", DISABLE_AUTOUPDATER="1",
                   CLAUDE_CODE_DISABLE_BACKGROUND_TASKS="1", CLAUDE_CODE_TMPDIR=str(tmp))
    # The program is not sandboxed. Keep its temporary files where its shell cannot write.
    process.update(dict.fromkeys(("TEMP", "TMP", "TMPDIR"), str(tmp)))
    process.update({key: os.environ[key] for key in PROFILE if key in os.environ})
    if WINDOWS:
        # Without the last one the shell tool is absent whenever non-essential traffic is off.
        process.update(HOME=process["USERPROFILE"], CLAUDE_CODE_USE_POWERSHELL_TOOL="1")
    return process, settings, record


@contextmanager
def environment(work, host, *, auth=False):
    with scratch(dir=work.parent, prefix="home-") as home:
        directory = str(home)
        codex = home / ".codex"
        codex.mkdir()
        if auth:
            origin = Path(os.getenv("CODEX_HOME", Path.home() / ".codex")) / "auth.json"
            if not origin.is_file():
                raise ValueError("Astra requires a Codex file login (auth.json)")
            shutil.copyfile(origin, codex / "auth.json")
        env = dict(HOME=directory, USERPROFILE=directory, CODEX_HOME=str(codex),
                   TEMP=str(work), TMP=str(work), TMPDIR=str(work), MW_TRIAL_WORK=str(work),
                   PYTHONNOUSERSITE="1", PYTHONDONTWRITEBYTECODE="1", PYTHONUTF8="1",
                   LANG="C.UTF-8", NO_COLOR="1")
        if WINDOWS:
            for key in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT", "SystemDrive",
                        "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "ProgramData"):
                if key in os.environ:
                    env[key] = os.environ[key]
            for key in ("LOCALAPPDATA", "APPDATA"):
                (home / key).mkdir()
                env[key] = str(home / key)
            system = Path(env["SystemRoot"]) / "System32"
            paths = [host, system, system.parent, system / "WindowsPowerShell/v1.0"]
        else:
            paths = [host, "/usr/bin", "/bin"]
        env["PATH"] = os.pathsep.join(map(str, paths))
        yield env


def command(sitter, work, host, prompt, settings=None):
    if PROGRAMS[sitter] == "codex":
        args = [program("codex"), "exec", "--json", "--ephemeral", "--skip-git-repo-check",
                "--ignore-user-config", "--ignore-rules", "--model", MODELS[sitter],
                "--sandbox", "workspace-write", "-c", f"model_reasoning_effort={EFFORTS[sitter]}",
                "-c", 'approval_policy="never"', "-c", 'web_search="disabled"',
                "-c", "project_doc_max_bytes=0", "-c", "sandbox_workspace_write.network_access=false",
                "-c", "sandbox_workspace_write.exclude_tmpdir_env_var=true",
                "-c", "sandbox_workspace_write.exclude_slash_tmp=true"]
        if WINDOWS:
            args += ["-c", "windows.sandbox=mxc"]
        for feature in ("apps", "plugins", "hooks", "memories", "multi_agent",
                        "multi_agent_v2", "browser_use", "image_generation", "computer_use"):
            args += ["--disable", feature]
        return args + ["-"]
    if PROGRAMS[sitter] == "claude":
        if settings is None:
            raise ValueError("Claude Code requires a settings file")
        args = [program("claude"), "-p", "--output-format", "stream-json", "--verbose",
                "--no-session-persistence", "--restricted", "--strict-mcp-config",
                "--disable-slash-commands", "--permission-mode", "dontAsk",
                "--tools", ",".join(claude_tools()),
                "--model", MODELS[sitter], "--effort", EFFORTS[sitter]]
        for folder in allowed_dirs(host):
            args += ["--add-dir", str(folder)]
        return args + ["--settings", str(settings)]
    reads = allowed_dirs(host)
    settings_obj = dict(toolPermission="proceed-in-sandbox", enableTerminalSandbox=True,
                        allowNonWorkspaceAccess=False, useG1Credits=False,
                        permissions=dict(allow=[f"read_file({p})" for p in reads] + [f"write_file({work})"],
                                         deny=["read_url(*)", "execute_url(*)", "mcp(*)"]))
    return [program("agy"), "--no-server", "--disable-slash-commands", "--mode", "accept-edits",
            "--sandbox", "--settings", json.dumps(settings_obj), "--model", MODELS[sitter],
            "--effort", EFFORTS[sitter], "--output-format", "stream-json", "--print", prompt]


def sandbox(args=()):
    # Both rebuilds include untrusted input. Never execute submitted Python on the host.
    return [program("codex"), *(["-c", "windows.sandbox=mxc"] if WINDOWS else []),
            "sandbox", "--permission-profile", ":workspace", "--", *args]


def resume_child(kernel, pid):
    """Popen closes the primary thread handle. Reopen it by owner while suspended."""
    import ctypes as c
    from ctypes import wintypes as w

    class ThreadEntry(c.Structure):
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("tid", w.DWORD),
                    ("owner", w.DWORD), ("base", w.LONG), ("delta", w.LONG), ("flags", w.DWORD)]

    kernel.CreateToolhelp32Snapshot.restype = kernel.OpenThread.restype = w.HANDLE
    snapshot = w.HANDLE(kernel.CreateToolhelp32Snapshot(0x4, 0))  # TH32CS_SNAPTHREAD
    if snapshot.value == w.HANDLE(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        entry = ThreadEntry(c.sizeof(ThreadEntry))
        more = kernel.Thread32First(snapshot, c.byref(entry))
        while more:
            if entry.owner == pid:
                thread = w.HANDLE(kernel.OpenThread(0x2, False, entry.tid))  # THREAD_SUSPEND_RESUME
                if not thread:
                    raise c.WinError(c.get_last_error())
                try:
                    if kernel.ResumeThread(thread) == -1:
                        raise c.WinError(c.get_last_error())
                    return
                finally:
                    kernel.CloseHandle(thread)
            more = kernel.Thread32Next(snapshot, c.byref(entry))
        raise OSError("cannot find suspended child thread")
    finally:
        kernel.CloseHandle(snapshot)


@contextmanager
def process_tree(args, **kwargs):
    """Own descendants even on timeout or Ctrl-C. Redirect both streams to files."""
    if WINDOWS:
        import ctypes as c
        kernel = c.WinDLL("kernel32", use_last_error=True)
        kernel.CreateJobObjectW.restype = c.c_void_p
        job = c.c_void_p(kernel.CreateJobObjectW(None, None))
        if not job:
            raise c.WinError(c.get_last_error())
        try:
            # CREATE_SUSPENDED closes the race between spawn and job membership.
            with subprocess.Popen(args, creationflags=0x4, **kwargs) as proc:
                try:
                    if not kernel.AssignProcessToJobObject(job, c.c_void_p(proc._handle)):
                        raise c.WinError(c.get_last_error())
                    resume_child(kernel, proc.pid)
                    yield proc
                finally:
                    kernel.TerminateJobObject(job, 1)
                    if proc.poll() is None:
                        proc.kill()
        finally:
            kernel.CloseHandle(job)
    else:
        with subprocess.Popen(args, start_new_session=True, **kwargs) as proc:
            try:
                yield proc
            finally:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass


def launch(args, work, env, limit, stdout, stderr, stdin=None):
    start = time.monotonic()
    with stdout.open("wb") as out, stderr.open("wb") as err:
        with process_tree(args, cwd=work, env=env, stdin=stdin or subprocess.DEVNULL,
                          stdout=out, stderr=err) as proc:
            try:
                code = proc.wait(timeout=max(0, limit - (time.monotonic() - start)))
            except subprocess.TimeoutExpired:
                code = None
    return dict(exit_code=code, timeout=code is None, seconds=time.monotonic() - start)
