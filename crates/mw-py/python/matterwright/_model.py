"""Record ordinary Python calls as a recipe. Only run evaluates geometry."""

import json
import keyword
import os
import sys
from collections.abc import Callable
from inspect import Parameter, Signature
from typing import TYPE_CHECKING, Any

from . import _native
from ._engine import (
    DEFAULT_PROJECT,
    Error,
    Path,
    Record,
    Revision,
    revision_id,
    open_engine,
    request,
)

CATALOG: dict[str, Record] = json.loads(_native.catalog())


def _integer(value: Any) -> bool:
    # A Boolean is an int in Python and a different kind in the catalog.
    return isinstance(value, int) and not isinstance(value, bool)


def _number(value: Any) -> bool:
    return _integer(value) or isinstance(value, float)


def _vector(value: Any) -> bool:
    return isinstance(value, (list, tuple)) and all(map(_number, value))


def _valid(kind: str, value: Any) -> bool:
    match kind:
        case "float":
            return _number(value)
        case "integer":
            return _integer(value)
        case "boolean":
            return type(value) is bool
        case "text":
            return isinstance(value, str)
        case "vec3":
            return _vector(value)
        case "points" | "faces":
            if isinstance(value, dict):
                return value.keys() == {"literal"} and isinstance(value["literal"], str)
            if not isinstance(value, (list, tuple)):
                return False
            if kind == "points":
                return all(map(_vector, value))
            return all(
                isinstance(face, (list, tuple)) and all(map(_integer, face))
                for face in value
            )
    return False


def _distance(a: str, b: str) -> int:
    """Edit distance, matching the command language's keyword suggestions."""
    row = list(range(len(b) + 1))
    for i, left in enumerate(a, 1):
        previous, row = row, [i]
        for j, right in enumerate(b, 1):
            row.append(min(row[-1] + 1, previous[j] + 1, previous[j - 1] + (left != right)))
    return row[-1]


class _Operations:
    if TYPE_CHECKING:
        # The registry determines the method names when the wheel is imported.
        def __getattr__(self, name: str) -> Callable[..., "Node"]: ...


class Node(_Operations):
    _scene: "Scene"
    _label: str

    def __init__(self, scene: "Scene", label: str) -> None:
        self._scene = scene
        self._label = label


class Scene(_Operations):
    units: str
    inputs: dict[str, str]
    _engine: _native.Engine
    _nodes: dict[str, Record]
    _outputs: dict[str, str]
    _declared: set[str]

    def __init__(
        self, units: str = "m", project: Path = DEFAULT_PROJECT, helper: Path | None = None
    ) -> None:
        self._engine = open_engine(project, helper)
        self.units = units
        self.inputs = {}
        self._nodes = {}
        self._outputs = {}
        self._declared = set()

    def _label(self, node: Node, operation: str) -> str:
        if not isinstance(node, Node) or node._scene is not self or node._label not in self._nodes:
            raise Error(f"{operation}: expected a node from this scene")
        return node._label

    def part(self, name: str, node: Node) -> None:
        if not isinstance(name, str):
            raise Error("part: name must be a str")
        if name in self._declared:
            raise Error(f"part: duplicate name {name!r}")
        self._outputs[name] = self._label(node, "part")
        self._declared.add(name)

    def run(
        self,
        parent: Revision | str | None = None,
        parts: list[str] | None = None,
        stats: bool = False,
    ) -> Revision:
        self._declared.clear()
        recipe = {
            "settings": {"units": self.units},
            "inputs": self.inputs,
            "nodes": self._nodes,
            "outputs": self._outputs,
        }
        result = request(
            self._engine, "run", recipe=recipe, parent=revision_id(parent), parts=parts, stats=stats
        )
        return Revision(self._engine, result)


def _input_fields(op: Record, chained: bool) -> list[Parameter]:
    fields = [Parameter("self", Parameter.POSITIONAL_ONLY)]
    for i in range(int(chained), len(op["inputs"])):
        fields.append(Parameter(f"mesh{i + 1}", Parameter.POSITIONAL_ONLY, annotation=Node))
    if op["repeat_last"]:
        fields.append(Parameter("more", Parameter.VAR_POSITIONAL, annotation=Node))
    return fields


def _aliases() -> dict[str, str]:
    # Snapshot builder names before installing any catalog methods.
    reserved = set(dir(Scene)) | set(dir(Node))
    reserved.update(Scene.__annotations__)
    reserved.update(Node.__annotations__)
    names = set(CATALOG)
    for op in CATALOG.values():
        reserved.update(field.name for field in _input_fields(op, False))
        names.update(p["name"] for p in op["params"])
    aliases = {}
    for name in sorted(names):
        if keyword.iskeyword(name) or name in reserved:
            aliases[name] = name + "_"
            reserved.add(aliases[name])
    return aliases


ALIASES = _aliases()


def spelling(name: str) -> str:
    return ALIASES.get(name, name)


def _operation(op: Record, chained: bool) -> Callable[..., Node]:
    name = op["name"]
    arity = len(op["inputs"])
    params = {p["name"]: p for p in op["params"]}
    aliases = {spelling(key): key for key in params}

    def call(owner: Scene | Node, /, *nodes: Node, **kwargs: Any) -> Node:
        if isinstance(owner, Node):
            scene = owner._scene
            nodes = (owner, *nodes)
        else:
            scene = owner
        if len(nodes) < arity or (len(nodes) > arity and not op["repeat_last"]):
            qualifier = "at least " if op["repeat_last"] else ""
            raise Error(f"{name}: expected {qualifier}{arity} positional mesh inputs")
        inputs = [scene._label(node, name) for node in nodes]
        values: Record = {}
        for key, value in kwargs.items():
            wire = aliases.get(key, key)
            if wire not in params:
                suggestion = min(aliases, key=lambda k: (_distance(key, k), k), default=None)
                hint = f", did you mean {suggestion}?" if suggestion else ""
                raise Error(f"{name}: unknown parameter {key}{hint}", suggestion=suggestion)
            if wire in values:
                raise Error(f"{name}: duplicate parameter {key}")
            kind = params[wire]["kind"]
            if not _valid(kind, value):
                raise Error(f"{name}: {key} expected {kind}")
            # Capture mutable arguments at the call, including reused point and face lists.
            if isinstance(value, dict):
                value = value.copy()
            elif kind in ("points", "faces"):
                value = tuple(map(tuple, value))
            elif kind == "vec3":
                value = tuple(value)
            values[wire] = value
        for key, param in params.items():
            if param["default"] is None and key not in values:
                raise Error(f"{name}: missing required parameter {spelling(key)}")
        caller = sys._getframe(1)
        location = f"{os.path.basename(caller.f_code.co_filename)}:{caller.f_lineno}"
        label = f"_{len(scene._nodes) + 1}"
        scene._nodes[label] = {
            "op": name,
            "version": op["version"],
            "inputs": inputs,
            "params": values,
            "location": location,
        }
        return Node(scene, label)

    fields = _input_fields(op, chained)
    for key, param in params.items():
        default = param["default"]
        fields.append(
            Parameter(
                spelling(key),
                Parameter.KEYWORD_ONLY,
                annotation=param["kind"],
                default=Parameter.empty if default is None else default,
            )
        )
    call.__name__ = spelling(name)
    call.__doc__ = op["description"]
    call.__signature__ = Signature(fields, return_annotation=Node)  # type: ignore[attr-defined]
    return call


for _name, _op in CATALOG.items():
    setattr(Scene, spelling(_name), _operation(_op, False))
    if _op["inputs"]:
        setattr(Node, spelling(_name), _operation(_op, True))
