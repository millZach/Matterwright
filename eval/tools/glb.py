"""Read stored triangle instances from a self-contained binary glTF scene."""

import base64
import hashlib
import json
import math
import struct
from collections import defaultdict
from fractions import Fraction as Q
from pathlib import Path

import numpy as np

from geometry import Undefined, cross, require, sub
from topology import Part


def unique_keys(items):
    obj = dict(items)
    require(len(obj) == len(items), "duplicate JSON key")
    return obj


def invalid_number(token):
    raise Undefined(f"non-finite number {token}")


def parse(data, *, parse_constant=invalid_number):
    return json.loads(data.decode("utf-8"), parse_float=Q, parse_constant=parse_constant,
                      object_pairs_hook=unique_keys)


def typed(value, kind, name):
    if kind is int:
        require(type(value) in (int, Q) and value.denominator == 1 and value >= 0,
                f"{name}: expected nonnegative integer")
        return int(value)
    require(isinstance(value, kind), f"invalid type for {name}")
    return value


def field(obj, name, kind, default=...):
    if name not in obj and default is not ...:
        return default
    return typed(obj[name], kind, name)


def record(doc, name, index):
    return typed(field(doc, name, list)[index], dict, name)


def unpack(data, notes):
    magic, version, length = struct.unpack_from("<4sII", data)
    require((magic, version, length) == (b"glTF", 2, len(data)), "invalid GLB header or size")
    pos = 12
    doc = binary = None
    while pos < length:
        size, tag = struct.unpack_from("<I4s", data, pos)
        pos += 8
        end = pos + size
        require(end <= length and not size % 4, "invalid GLB chunk size")
        if doc is None:
            require(tag == b"JSON", "missing GLB JSON chunk")
            # Only non-finite tokens become floats. Reject them at the field that uses them.
            doc = typed(parse(data[pos:end], parse_constant=float), dict, "GLB JSON")
            asset = field(doc, "asset", dict)
            require(field(asset, "version", str) == "2.0", "expected glTF 2.0")
        elif tag == b"BIN\0":
            require(binary is None, "duplicate BIN chunk")
            binary = memoryview(data)[pos:end]
        else:
            require(tag != b"JSON", "duplicate JSON chunk")
            notes.add("Skipped unknown GLB chunk")
        pos = end
    require(doc is not None, "missing GLB scene")
    for name in field(doc, "extensionsRequired", list, []):
        typed(name, str, "extensionsRequired")
        require(name == "KHR_mesh_quantization", f"unsupported required extension {name}")
    buffers = []
    for i, desc in enumerate(field(doc, "buffers", list, [])):
        typed(desc, dict, "buffers")
        if "uri" in desc:
            header, _, payload = field(desc, "uri", str).partition(",")
            require(header.startswith("data:") and header.endswith(";base64"),
                    "external or unsupported buffer")
            raw = base64.b64decode(payload, validate=True)
        else:
            require(i == 0 and binary is not None, "missing binary buffer")
            raw = binary
        size = field(desc, "byteLength", int)
        require(size <= len(raw), "truncated buffer")
        buffers.append(raw[:size])
    return doc, buffers


TYPES = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
INDICES = (5121, 5123, 5125)


class NonFinitePosition(Undefined):
    pass


class Reader:
    def __init__(self, data, notes):
        self.doc, self.buffers = unpack(data, notes)
        self.notes = notes
        self.cache = {}

    def array(self, desc, count, width, kind):
        view = record(self.doc, "bufferViews", field(desc, "bufferView", int))
        buf = self.buffers[field(view, "buffer", int)]
        start = field(view, "byteOffset", int, 0)
        size = field(view, "byteLength", int)
        offset = field(desc, "byteOffset", int, 0)
        dtype = np.dtype(TYPES[kind])
        row = width * dtype.itemsize
        stride = field(view, "byteStride", int, row)
        require(stride >= row and start + size <= len(buf)
                and offset + (count-1)*stride + row <= size, "accessor exceeds buffer view")
        return np.ndarray((count, width), dtype, buf, start+offset, (stride, dtype.itemsize))

    def accessor(self, index, position):
        desc = record(self.doc, "accessors", index)
        count, kind = field(desc, "count", int), field(desc, "componentType", int)
        require(0 < count <= 10_000_000, "empty or oversized accessor")
        normal = field(desc, "normalized", bool, False)
        shape = field(desc, "type", str)
        width = 3 if position else 1
        if position:
            require(shape == "VEC3" and kind in TYPES and kind != 5125
                    and not (normal and kind == 5126), "unsupported POSITION accessor")
        else:
            require(shape == "SCALAR" and kind in INDICES and not normal,
                    "unsupported index accessor")
        if "bufferView" in desc:
            rows = self.array(desc, count, width, kind)
        else:
            rows = np.zeros((count, width), TYPES[kind])
        if "sparse" in desc:
            sparse = field(desc, "sparse", dict)
            n = field(sparse, "count", int)
            ix = field(sparse, "indices", dict)
            index_type = field(ix, "componentType", int)
            require(0 < n <= count and index_type in INDICES, "bad sparse accessor")
            ids = self.array(ix, n, 1, index_type).ravel()
            require(ids[-1] < count and np.all(ids[1:] > ids[:-1]), "bad sparse indices")
            rows = rows.copy()
            rows[ids] = self.array(field(sparse, "values", dict), n, width, kind)
        if not position:
            return rows.ravel()
        if not np.isfinite(rows).all():
            raise NonFinitePosition("non-finite position")
        if normal:
            limit = int(np.iinfo(rows.dtype).max)
            return [tuple(Q(max(-limit, x), limit) for x in p) for p in rows.tolist()]
        return [tuple(map(Q, p)) for p in rows.tolist()]

    def primitive(self, prim):
        mode = field(prim, "mode", int, 4)
        if mode < 4:
            self.notes.add("Skipped points or lines")
            return None
        require(mode <= 6, "unknown primitive mode")
        if field(prim, "targets", list, []):
            self.notes.add("Ignored morph targets")
        pos = field(field(prim, "attributes", dict), "POSITION", int)
        if pos not in self.cache:
            self.cache[pos] = self.accessor(pos, True)
        points = self.cache[pos]
        ids = (self.accessor(field(prim, "indices", int), False) if "indices" in prim
               else np.arange(len(points)))
        require(len(ids) >= 3 and ids.max() < len(points), "invalid triangle indices")
        if mode == 4:
            require(len(ids) % 3 == 0, "incomplete triangle")
            faces = ids.reshape(-1, 3)
        elif mode == 5:
            faces = np.column_stack((ids[:-2], ids[1:-1], ids[2:]))
            faces[1::2, :2] = faces[1::2, 1::-1].copy()
        else:
            faces = np.column_stack((np.full_like(ids[1:-1], ids[0]), ids[1:-1], ids[2:]))
        return pos, faces.tolist()


def vector(node, name, n, default=...):
    values = field(node, name, list, default)
    require(len(values) == n and all(type(v) in (int, Q) for v in values),
            f"{name} needs {n} finite numbers")
    return list(map(Q, values))


IDENTITY = ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))


def transform(node):
    if "matrix" in node:
        require(not node.keys() & {"translation", "scale", "rotation"}, "matrix and TRS")
        m = vector(node, "matrix", 16)
        require(m[3::4] == [0, 0, 0, 1], "non-affine matrix")
        return [m[i::4] for i in range(4)]
    t = vector(node, "translation", 3, [0]*3)
    s = vector(node, "scale", 3, [1]*3)
    x, y, z, w = vector(node, "rotation", 4, [0, 0, 0, 1])
    n = x*x + y*y + z*z + w*w
    require(Q("0.995")**2 <= n <= Q("1.005")**2, "rotation length outside [0.995, 1.005]")
    # Divide the quadratic form by the squared length to normalize without a square root.
    r = [[n-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
         [2*(x*y+z*w), n-2*(x*x+z*z), 2*(y*z-x*w)],
         [2*(x*z-y*w), 2*(y*z+x*w), n-2*(x*x+y*y)]]
    return [[v*k/n for v, k in zip(row, s)] + [a] for row, a in zip(r, t)] + [IDENTITY[3]]


def multiply(a, b):
    return [[sum(x*y for x, y in zip(row, col)) for col in zip(*b)] for row in a]


def world_points(matrix, points):
    if tuple(map(tuple, matrix)) == IDENTITY:
        for x, y, z in points:
            yield x, -z, y
        return
    # Clear the denominators once, so transforming a large mesh uses integer products.
    d = math.lcm(*(v.denominator for row in matrix for v in row))
    m = [[int(x*d) for x in row] for row in matrix[:3]]
    for p in points:
        k = math.lcm(*(v.denominator for v in p))
        x, y, z = (int(v*k) for v in p)
        a, b, c = (Q(i*x+j*y+l*z+t*k, k*d) for i, j, l, t in m)
        yield a, -c, b


class Delivery:
    def __init__(self, path, names):
        self.file = dict(path=str(path), bytes=None, sha256=None)
        self.notes, self.parts, self.errors = set(), {}, {}
        self.ambiguous = set()
        self.error = None
        try:
            raw = Path(path).read_bytes()
            self.file.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
            self.read(Reader(raw, self.notes), names)
        except Exception as e:
            self.error = f"Unreadable GLB: {e}"
            self.notes.add(self.error)

    def part(self, name, delivery=None):
        if self.error:
            raise Undefined(self.error)
        where = f" in the {delivery} delivery" if delivery else ""
        if name in self.ambiguous:
            raise Undefined(f"ambiguous part {name}{where}")
        if name in self.errors:
            raise Undefined(self.errors[name])
        if name not in self.parts:
            raise Undefined(f"missing part {name}{where}")
        if self.parts[name] is None:
            raise Undefined(f"no triangles for {name}{where}")
        return self.parts[name]

    def read(self, reader, names):
        doc = reader.doc
        if field(doc, "animations", list, []):
            self.notes.add("Ignored animations")
        if field(doc, "skins", list, []):
            self.notes.add("Ignored skins")
        scene = record(doc, "scenes", field(doc, "scene", int, 0))
        stack = [(typed(i, int, "nodes"), None, IDENTITY, 0, None)
                 for i in field(scene, "nodes", list, [])]
        instances, node_names, meshes = {}, defaultdict(list), defaultdict(list)
        while stack:
            i, parent, world, peak, error = stack.pop()
            node = record(doc, "nodes", i)
            require(i not in instances, "cycle or repeated scene node")
            if error is None:
                try:
                    local = transform(node)
                    world = multiply(world, local)
                    peak = max(peak, *(abs(row[3]) for row in local[:3]))
                except Undefined as exc:
                    error = f"invalid node transform: {exc}"
                    self.notes.add(error)
            mesh_id = field(node, "mesh", int, None)
            instances[i] = (mesh_id, parent, world, peak, error)
            node_names[field(node, "name", str, None)].append(i)
            if "skin" in node:
                self.notes.add("Ignored skins")
            if mesh_id is not None:
                mesh = record(doc, "meshes", mesh_id)
                meshes[field(mesh, "name", str, None)].append(i)
            stack.extend((typed(j, int, "children"), i, world, peak, error)
                         for j in field(node, "children", list, []))

        claims = defaultdict(list)
        for name in sorted(names):
            roots = node_names[name] or meshes[name]
            # An ambiguous name claims no root, by node or by mesh.
            if len(node_names[name]) > 1 or len({instances[i][0] for i in roots}) > 1:
                self.ambiguous.add(name)
                continue
            for i in roots:
                claims[i].append(name)
        for roots in claims.values():
            if len(roots) > 1:
                self.ambiguous.update(roots)

        owners = {}
        blocks = defaultdict(list)
        self.grid = 1
        for i, (mesh_id, parent, world, peak, error) in instances.items():
            name = claims[i][0] if i in claims else owners.get(parent)
            owners[i] = name
            if mesh_id is None:
                continue
            if error is not None:
                self.errors[name] = f"{name}: {error}"
                continue
            # Primitives can share a large accessor. Transform it once per instance.
            groups = defaultdict(list)
            mesh = record(doc, "meshes", mesh_id)
            for prim in field(mesh, "primitives", list):
                try:
                    block = reader.primitive(typed(prim, dict, "primitives"))
                except NonFinitePosition as exc:
                    self.errors[name] = f"{name}: {exc}"
                    self.notes.add(str(exc))
                    continue
                if block and name is not None:
                    pos, triangles = block
                    groups[pos].extend(triangles)
            for pos, faces in groups.items():
                raw = reader.cache[pos]
                pts = list(world_points(world, raw))
                for p in pts:
                    self.grid = math.lcm(self.grid, *(v.denominator for v in p))
                blocks[name].append((pts, faces, raw, peak))
        reader.cache.clear()
        for name, pieces in blocks.items():
            faces = []
            high = 0
            for pts, indices, raw, peak in pieces:
                points = [tuple(int(x*self.grid) for x in p) for p in pts]
                used = set()
                for i, j, k in indices:
                    a, b, c = points[i], points[j], points[k]
                    if not any(cross(sub(b, a), sub(c, a))):
                        # Zero-area strip connectors carry no surface.
                        self.notes.add("Skipped zero-area triangles")
                        continue
                    faces.append((a, b, c))
                    used.update((i, j, k))
                if used:
                    high = max(high, peak, max(abs(x) for i in used for x in raw[i]))
            if faces:
                self.parts[name] = Part(faces, high)
        for owners in claims.values():
            for name in owners:
                self.parts.setdefault(name, None)
