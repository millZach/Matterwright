"""Read the small, self-contained OBJ subset used as grading evidence."""

import hashlib
import math
import os
import re
from collections import defaultdict
from fractions import Fraction as Q
from pathlib import Path

from geometry import cross, require, sub


def validate_input(c):
    # Apply the same path rules on either platform, including Windows drives,
    # alternate streams and device names that can have file extensions.
    name = c["obj"]
    require(isinstance(name, str) and re.fullmatch(r'[^\\/:*?"<>|\x00-\x1f]+\.obj', name)
            and not re.fullmatch(r"CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³]",
                                 name.split(".")[0].rstrip(), re.I),
            "obj must be a sibling .obj file name")
    require(isinstance(c["sha256"], str) and re.fullmatch("[a-f0-9]{64}", c["sha256"]),
            "expected a lowercase sha256 pin")
    require(c.get("min") == c.get("max") == 0, "input needs min and max of zero")


def inside(path, folder):
    # One folder has several spellings on Windows (a short 8.3 name or an
    # extended-length prefix), and resolve leaves a missing file's as given.
    return path.parent.exists() and path.parent.samefile(folder)


def sibling(checks, name, out):
    folder = Path(checks).parent.resolve()
    source = folder / name
    try:
        resolved = source.resolve()
    except RuntimeError as exc:
        raise ValueError(f"{name}: circular link") from exc
    require(inside(resolved, folder) and not resolved.is_dir(),
            f"{name} must be a sibling file")
    if out is not None:
        # A missing input is protected too, also through a dangling link.
        # Existing files can also be hard links.
        # Windows also drops trailing dots and spaces from an ordinary path.
        target = (Path(os.path.abspath(out)) if os.name == "nt" else Path(out)).resolve()
        if ((inside(target, folder)
                and os.path.normcase(target.name) == os.path.normcase(resolved.name)) or
                (target.exists() and resolved.exists() and target.samefile(resolved))):
            raise ValueError(f"--out would replace the input {name}")
    return resolved


def triangles(raw, notes):
    points, faces = [], []
    grid = 1
    # Only LF ends a line and only spaces and tabs separate fields. splitlines and
    # split also stop at a lone CR and at Unicode separators, which could turn the
    # rest of a comment into geometry.
    for n, line in enumerate(raw.decode("utf-8").split("\n"), 1):
        require("\r" not in line, f"line {n}: carriage return without a line feed")
        fields = re.findall(r"[^ \t]+", line.partition("#")[0])
        if not fields or fields[0] == "o":
            continue
        tag, *values = fields
        if tag == "v":
            require(len(values) == 3 and all(re.fullmatch(
                r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?", v)
                for v in values), f"line {n}: expected three decimal coordinates")
            p = tuple(map(Q, values))
            grid = math.lcm(grid, *(x.denominator for x in p))
            points.append(p)
        elif tag == "f":
            require(len(values) == 3 and all(re.fullmatch("[0-9]+", v) for v in values),
                    f"line {n}: expected three vertex indices")
            indices = tuple(map(int, values))
            require(1 <= min(indices) and max(indices) <= len(points),
                    f"line {n}: vertex index out of range")
            faces.append((n, indices))
        else:
            raise ValueError(f"line {n}: unsupported OBJ record {tag}")

    points = [tuple(int(x*grid) for x in p) for p in points]
    surface = []
    for n, indices in faces:
        a, b, c = (points[i-1] for i in indices)
        if any(cross(sub(b, a), sub(c, a))):
            surface.append((a, b, c))
        else:
            notes.append(f"line {n}: skipped zero-area triangle")
    require(surface, "no nondegenerate triangles")
    return grid, surface


class Input:
    """One immutable snapshot with a grid in steps per assignment unit."""

    def __init__(self, path, pins):
        self.file = dict(bytes=None, sha256=None, normalized_sha256=None, notes=[])
        self.error = None
        try:
            require(path.is_file(), "missing or unreadable file")
            raw = path.read_bytes()
            normalized = raw.replace(b"\r\n", b"\n")
            self.file.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest(),
                             normalized_sha256=hashlib.sha256(normalized).hexdigest())
            if self.file["normalized_sha256"] in pins:
                self.grid, self.faces = triangles(normalized, self.file["notes"])
        except (OSError, ValueError, ArithmeticError) as exc:
            self.error = str(exc)

    def verify(self, c):
        name = c["obj"]
        if self.file["normalized_sha256"] is not None:
            require(self.file["normalized_sha256"] == c["sha256"], f"{name}: sha256 mismatch")
        require(self.error is None, f"{name}: {self.error}")


def read_inputs(checks, records, out):
    paths, pins = {}, defaultdict(set)
    for c in records:
        if "obj" in c:
            name = c["obj"]
            if name not in paths:
                paths[name] = sibling(checks, name, out)
            pins[paths[name]].add(c["sha256"])
    snapshots = {p: Input(p, approved) for p, approved in pins.items()}
    return {name: snapshots[path] for name, path in paths.items()}
