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


def parse(data):
    return json.loads(data.decode("utf-8"), parse_float=Q, parse_constant=invalid_number,
                      object_pairs_hook=unique_keys)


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
            doc = parse(data[pos:end])
            require(doc["asset"]["version"] == "2.0", "expected glTF 2.0")
        elif tag == b"BIN\0":
            require(binary is None, "duplicate BIN chunk")
            binary = memoryview(data)[pos:end]
        else:
            require(tag != b"JSON", "duplicate JSON chunk")
            notes.add("Skipped unknown GLB chunk")
        pos = end
    require(doc is not None, "missing GLB scene")
    for name in doc.get("extensionsRequired", []):
        require(name == "KHR_mesh_quantization", f"unsupported required extension {name}")
    buffers = []
    for i, desc in enumerate(doc.get("buffers", [])):
        if "uri" in desc:
            header, _, payload = desc["uri"].partition(",")
            require(header.startswith("data:") and header.endswith(";base64"),
                    "external or unsupported buffer")
            raw = base64.b64decode(payload, validate=True)
        else:
            require(i == 0 and binary is not None, "missing binary buffer")
            raw = binary
        size = natural(desc["byteLength"])
        require(size <= len(raw), "truncated buffer")
        buffers.append(raw[:size])
    return doc, buffers


def natural(x):
    require(type(x) is int and x >= 0, "expected nonnegative integer")
    return x


def get(items, index):
    return items[natural(index)]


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
        view = get(self.doc["bufferViews"], desc["bufferView"])
        buf = get(self.buffers, view["buffer"])
        start = natural(view.get("byteOffset", 0))
        size = natural(view["byteLength"])
        offset = natural(desc.get("byteOffset", 0))
        dtype = np.dtype(TYPES[kind])
        row = width * dtype.itemsize
        stride = natural(view.get("byteStride", row))
        require(stride >= row and start + size <= len(buf)
                and offset + (count-1)*stride + row <= size, "accessor exceeds buffer view")
        return np.ndarray((count, width), dtype, buf, start+offset, (stride, dtype.itemsize))

    def accessor(self, index, position):
        desc = get(self.doc["accessors"], index)
        count, kind = natural(desc["count"]), desc["componentType"]
        require(0 < count <= 10_000_000, "empty or oversized accessor")
        normal = desc.get("normalized", False)
        width = 3 if position else 1
        if position:
            require(desc["type"] == "VEC3" and kind in TYPES and kind != 5125
                    and not (normal and kind == 5126), "unsupported POSITION accessor")
        else:
            require(desc["type"] == "SCALAR" and kind in INDICES and not normal,
                    "unsupported index accessor")
        if "bufferView" in desc:
            rows = self.array(desc, count, width, kind)
        else:
            rows = np.zeros((count, width), TYPES[kind])
        if "sparse" in desc:
            sparse = desc["sparse"]
            n = natural(sparse["count"])
            ix = sparse["indices"]
            require(0 < n <= count and ix["componentType"] in INDICES, "bad sparse accessor")
            ids = self.array(ix, n, 1, ix["componentType"]).ravel()
            require(ids[-1] < count and np.all(ids[1:] > ids[:-1]), "bad sparse indices")
            rows = rows.copy()
            rows[ids] = self.array(sparse["values"], n, width, kind)
        if not position:
            return rows.ravel()
        if not np.isfinite(rows).all():
            raise NonFinitePosition("non-finite position")
        if normal:
            limit = int(np.iinfo(rows.dtype).max)
            return [tuple(Q(max(-limit, x), limit) for x in p) for p in rows.tolist()]
        return [tuple(map(Q, p)) for p in rows.tolist()]

    def primitive(self, prim):
        mode = natural(prim.get("mode", 4))
        if mode < 4:
            self.notes.add("Skipped points or lines")
            return None
        require(mode <= 6, "unknown primitive mode")
        if prim.get("targets"):
            self.notes.add("Ignored morph targets")
        pos = natural(prim["attributes"]["POSITION"])
        if pos not in self.cache:
            self.cache[pos] = self.accessor(pos, True)
        points = self.cache[pos]
        ids = (self.accessor(prim["indices"], False) if "indices" in prim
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


def vector(values, n):
    require(isinstance(values, list) and len(values) == n
            and all(type(v) in (int, Q) for v in values), "invalid node transform")
    return list(map(Q, values))


IDENTITY = ((1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1))


def transform(node):
    if "matrix" in node:
        require(not node.keys() & {"translation", "scale", "rotation"}, "matrix and TRS")
        m = vector(node["matrix"], 16)
        require(m[3::4] == [0, 0, 0, 1], "non-affine matrix")
        return [m[i::4] for i in range(4)]
    t = vector(node.get("translation", [0]*3), 3)
    s = vector(node.get("scale", [1]*3), 3)
    x, y, z, w = vector(node.get("rotation", [0, 0, 0, 1]), 4)
    # Use the stored quaternion components in the glTF rotation polynomial.
    r = [[1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
         [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)],
         [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]]
    return [[v*k for v, k in zip(row, s)] + [a] for row, a in zip(r, t)] + [IDENTITY[3]]


def multiply(a, b):
    return [[sum(x*y for x, y in zip(row, col)) for col in zip(*b)] for row in a]


def world_points(matrix, points):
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
        self.error = None
        try:
            raw = Path(path).read_bytes()
            self.file.update(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
            self.read(Reader(raw, self.notes), names)
        except Exception as e:
            self.error = f"Unreadable GLB: {e}"
            self.notes.add(self.error)

    def part(self, name):
        if self.error:
            raise Undefined(self.error)
        if name in self.errors:
            raise Undefined(self.errors[name])
        require(name in self.parts, f"missing part {name}")
        return self.parts[name]

    def read(self, reader, names):
        doc = reader.doc
        if doc.get("animations"):
            self.notes.add("Ignored animations")
        if doc.get("skins"):
            self.notes.add("Ignored skins")
        scene = get(doc["scenes"], doc.get("scene", 0))
        stack = [(i, None, IDENTITY, 0) for i in scene.get("nodes", [])]
        instances, node_names, meshes = {}, defaultdict(list), defaultdict(list)
        while stack:
            i, parent, world, peak = stack.pop()
            node = get(doc["nodes"], i)
            require(i not in instances, "cycle or repeated scene node")
            local = transform(node)
            world = multiply(world, local)
            peak = max(peak, *(abs(row[3]) for row in local[:3]))
            instances[i] = (node, parent, world, peak)
            node_names[node.get("name")].append(i)
            if "skin" in node:
                self.notes.add("Ignored skins")
            if "mesh" in node:
                mesh = get(doc["meshes"], node["mesh"])
                meshes[mesh.get("name")].append(i)
            stack.extend((j, i, world, peak) for j in node.get("children", []))

        claims = defaultdict(list)
        for name in sorted(names):
            roots = node_names[name] or meshes[name]
            if len(node_names[name]) > 1 or (not node_names[name] and len({
                    instances[i][0]["mesh"] for i in roots}) > 1):
                self.errors[name] = f"ambiguous part {name}"
            for i in roots:
                claims[i].append(name)
        for roots in claims.values():
            if len(roots) > 1:
                for name in roots:
                    self.errors[name] = f"ambiguous part {name}"

        owners = {}
        blocks = defaultdict(list)
        self.grid = 1
        for i, (node, parent, world, peak) in instances.items():
            name = claims[i][0] if i in claims else owners.get(parent)
            owners[i] = name
            if "mesh" not in node:
                continue
            # Primitives can share a large accessor. Transform it once per instance.
            groups = defaultdict(list)
            for prim in doc["meshes"][node["mesh"]]["primitives"]:
                try:
                    block = reader.primitive(prim)
                except NonFinitePosition as exc:
                    self.errors[name] = f"{name}: {exc}"
                    self.notes.add(str(exc))
                    continue
                if block and name is not None:
                    pos, triangles = block
                    groups[pos].extend(triangles)
            for pos, faces in groups.items():
                raw = reader.cache[pos]
                high = max(peak, max(abs(x) for p in raw for x in p))
                pts = list(world_points(world, raw))
                for p in pts:
                    self.grid = math.lcm(self.grid, *(v.denominator for v in p))
                blocks[name].append((pts, faces, high))
        reader.cache.clear()
        for name, pieces in blocks.items():
            faces = []
            for pts, indices, _ in pieces:
                points = [tuple(int(x*self.grid) for x in p) for p in pts]
                for i, j, k in indices:
                    a, b, c = points[i], points[j], points[k]
                    if not any(cross(sub(b, a), sub(c, a))):
                        # Zero-area strip connectors carry no surface.
                        self.notes.add("Skipped zero-area triangles")
                        continue
                    faces.append((a, b, c))
            if faces:
                self.parts[name] = Part(faces, max(high for _, _, high in pieces))
        for owners in claims.values():
            for name in owners:
                if name not in self.parts:
                    self.errors.setdefault(name, f"no triangles for {name}")
