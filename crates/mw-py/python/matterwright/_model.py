"""Record ordinary Python calls as a recipe. Only run evaluates geometry."""

import json
import keyword
import math
import os
import re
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
    identity,
    open_engine,
    request,
)

CATALOG: dict[str, Record] = json.loads(_native.catalog())


def spelling(name: str) -> str:
    return name + "_" if keyword.iskeyword(name) else name


def _number(value: Any) -> bool:
    try:
        return type(value) in (int, float) and math.isfinite(value)
    except OverflowError:
        return False


def _vector(value: Any) -> bool:
    return isinstance(value, (list, tuple)) and len(value) == 3 and all(map(_number, value))


def _valid(kind: str, value: Any) -> bool:
    match kind:
        case "float":
            return _number(value)
        case "integer":
            return type(value) is int and -(2**63) <= value < 2**63
        case "boolean":
            return type(value) is bool
        case "text":
            return (
                isinstance(value, str)
                and not re.search(r"[\x00-\x1f\x7f-\x9f\ud800-\udfff]", value)
                and len(value.encode()) <= 256
            )
        case "vec3":
            return _vector(value)
        case "points" | "faces":
            if isinstance(value, dict):
                return (
                    value.keys() == {"literal"}
                    and isinstance(value["literal"], str)
                    and re.fullmatch("[0-9a-fA-F]{64}", value["literal"]) is not None
                )
            if not isinstance(value, (list, tuple)):
                return False
            if kind == "points":
                return all(map(_vector, value))
            return all(
                isinstance(face, (list, tuple))
                and all(type(i) is int and 0 <= i < 2**32 for i in face)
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
    def __init__(self, scene: "Scene", label: str) -> None:
        self._scene = scene
        self._label = label


class Scene(_Operations):
    def __init__(
        self, units: str = "m", project: Path = DEFAULT_PROJECT, helper: Path | None = None
    ) -> None:
        self._engine = open_engine(project, helper)
        self.units = units
        self.inputs: dict[str, str] = {}
        self._nodes: dict[str, Record] = {}
        self._outputs: dict[str, str] = {}

    def _label(self, node: Node, operation: str) -> str:
        if not isinstance(node, Node) or node._scene is not self:
            raise Error(f"{operation}: expected a node from this scene")
        return node._label

    def part(self, name: str, node: Node) -> None:
        if not isinstance(name, str) or not name.strip():
            raise Error("part: expected a nonempty name")
        self._outputs[name] = self._label(node, "part")

    def run(
        self,
        parent: Revision | str | None = None,
        parts: list[str] | None = None,
        stats: bool = False,
    ) -> Revision:
        recipe = {
            "settings": {"units": self.units},
            "inputs": self.inputs,
            "nodes": self._nodes,
            "outputs": self._outputs,
        }
        result = request(
            self._engine, "run", recipe=recipe, parent=identity(parent), parts=parts, stats=stats
        )
        return Revision(self._engine, result)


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

    fields = [Parameter("self", Parameter.POSITIONAL_ONLY)]
    for i in range(int(chained), arity):
        fields.append(Parameter(f"mesh{i + 1}", Parameter.POSITIONAL_ONLY, annotation=Node))
    if op["repeat_last"]:
        fields.append(Parameter("more", Parameter.VAR_POSITIONAL, annotation=Node))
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
