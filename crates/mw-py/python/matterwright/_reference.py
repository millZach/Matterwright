"""Render the registry in Python and reuse the engine's protocol notes and example."""

import json
from collections.abc import Callable
from inspect import Parameter, signature
from tempfile import TemporaryDirectory

from . import _model
from ._engine import Record, Revision, import_file, open_engine, request, revision


def _operation(op: Record) -> str:
    args = list(op["inputs"])
    if op["repeat_last"]:
        args.append("*more")
    units = []
    for param in op["params"]:
        key = _model.spelling(param["name"])
        default = param["default"]
        value = param["kind"].capitalize() if default is None else repr(default)
        args.append(f"{key}={value}")
        if default == []:
            units.append(f"{key}:{param['kind'].capitalize()}")
        if param["unit"]:
            units.append(f"{key}:{param['unit']}")
    notes = " ".join([f"v{op['version']}", *units, op["description"]])
    return f"scene.{_model.spelling(op['name'])}({', '.join(args)})  # {notes}"


def _args(method: Callable[..., object]) -> str:
    return ", ".join(
        str(p.replace(annotation=Parameter.empty))
        for p in signature(method).parameters.values()
        if p.name != "self"
    )


def text() -> str:
    # A reference request needs a session but must leave the caller's directory untouched.
    with TemporaryDirectory() as project:
        source = request(open_engine(project, None), "reference")["text"]
    paths = source[source.index("Paths resolve") : source.index("Named commands")]
    notes, example = source[source.index("Use result.revision") :].split("\nWorked exchange\n")
    notes = notes.replace("result.revision", "rev.id").replace("new script", "new scene")
    notes = notes.replace(
        "For compare, set\nrevision to the new ID and before to",
        "Call compare on\nthe new revision with before set to",
    )
    index = source.split("Read result if ok, else error.message.\n")[1].split("\n\n")[0]
    help_text = {line.split()[0]: line.split("  ", 1)[1] for line in index.splitlines()}
    methods = "\n".join(
        f"rev.{name}({_args(getattr(Revision, name))})  {help_text[name]}"
        for name in help_text
        if hasattr(Revision, name)
    )
    start, run, check, reply = map(json.loads, example.splitlines()[1:])
    assignment, output = start["script"].splitlines()
    operation = _model.spelling(assignment.split("=", 1)[1])
    name = output.removeprefix("part ")
    # The script quotes a part name as JSON when it is not a plain word.
    part = json.JSONDecoder().raw_decode(name)[0] if name[:1] == '"' else name.split("=", 1)[0]
    operations = "\n".join(map(_operation, _model.CATALOG.values()))
    aliases = ", ".join(f"{alias} for {name}" for name, alias in _model.ALIASES.items())
    spellings = f" Use {aliases}." if aliases else ""
    return f"""import matterwright as mw
scene = mw.Scene({_args(_model.Scene)})
scene.part({_args(_model.Scene.part)}) names an output (at least one). scene.inputs[name] = '64hex' records provenance.
Each part name can be declared once, then reused after scene.run() succeeds or fails.
run() checks the form of every recorded call, used or not. After a malformed argument, start a new Scene.
Each call below returns a mesh node. Pass mesh nodes positionally, then keyword parameters.
mesh.op(...) means scene.op(mesh, ...). *more repeats the last mesh zero or more times.
Replace bare type names with required arguments. Other values show defaults and types.
Text is str, Float is finite, Integer is int, Boolean is bool. Vec3=[x,y,z], Points=[Vec3,...],
Faces=[[i,j,k,...],...]. A stored array is {{"literal":"64hex"}}.
Append _ to Python keywords and names reserved by the builder or mesh inputs.{spellings}
Comments give pinned versions and units. scene means scene units. Angles use degrees.
{operations}

Requests
mw.reference() returns this text. python -m matterwright reference prints it.
rev = scene.run({_args(_model.Scene.run)})  Save the revision. Read rev.id, rev.units, rev.parts and rev.stats.
rev = mw.revision({_args(revision)})  Open a saved revision.
{methods}
result = mw.import_file({_args(import_file)})  {help_text["import"]}
Open the import result with mw.revision(result["revision"], project=...).
On a reopened revision, rev.parts maps names to IDs and rev.describe() gives measurements.
Set helper to the mw executable to run geometry requests in fresh processes.
Review and pins require helper or mw on PATH.
Revision methods and import_file return result dictionaries. On failure mw.Error has message and details.
Use dictionaries and lists for checks, regions and options (JSON true/false/null become True/False/None).
? means optional.
{paths}
{notes}
Worked example
import matterwright as mw
scene = mw.Scene()
scene.part({json.dumps(part)}, scene.{operation}())
rev = scene.run()
print(rev.units, rev.parts)
print(rev.check({check["checks"]!r})["checks"])

Output
{run["result"]["units"]} {run["result"]["parts"]!r}
{reply["result"]["checks"]!r}
"""
