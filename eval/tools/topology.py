"""Part-local incidence, winding and shell volumes on the exact world grid."""

from bisect import bisect_left, bisect_right
from collections import defaultdict
from fractions import Fraction as Q
from functools import cached_property

from geometry import Tree, bounds, cross, dot, edges, line_key, require, sub
from sections import section


def components(graph):
    unseen = set(graph)
    while unseen:
        stack = [unseen.pop()]
        group = []
        while stack:
            i = stack.pop()
            group.append(i)
            for j in graph[i]:
                if j in unseen:
                    unseen.remove(j)
                    stack.append(j)
        yield group


def chains(faces):
    """Cut overlapping edges at every endpoint, even across primitive seams."""
    lines = defaultdict(list)
    for i, face in enumerate(faces):
        for a, b in edges(face):
            u, v = (a, b) if a < b else (b, a)
            lines[line_key(u, v)].append((u, v, i, a < b))
    while lines:
        _, spans = lines.popitem()
        if all(row[:2] == spans[0][:2] for row in spans):
            yield *spans[0][:2], [(i, sign) for _, _, i, sign in spans]
            continue
        events = defaultdict(list)
        for u, v, i, sign in spans:
            events[u].append((i, sign))
            events[v].append((i, sign))
        active = {}
        for p in sorted(events):
            if active:
                yield prev, p, list(active.items())
            for i, sign in events[p]:
                if i in active:
                    del active[i]
                else:
                    active[i] = sign
            prev = p


def interrupted(boundary):
    """A free edge may pass through another boundary vertex without being split."""
    order = [sorted(boundary, key=lambda p: p[i]) for i in range(3)]
    axes = [[p[i] for p in row] for i, row in enumerate(order)]
    for a, neighbors in boundary.items():
        for b in neighbors:
            if b <= a:
                continue
            spans = []
            for i, axis in enumerate(axes):
                if a[i] != b[i]:
                    start = bisect_right(axis, min(a[i], b[i]))
                    stop = bisect_left(axis, max(a[i], b[i]))
                    spans.append((stop-start, i, start, stop))
            _, i, start, stop = min(spans)
            if any(not any(cross(sub(p, a), sub(b, a))) for p in order[i][start:stop]):
                return True
    return False


class Topology:
    def __init__(self, faces):
        adjacent = [[] for _ in faces]
        boundary = defaultdict(list)
        fans = defaultdict(list)
        valid_edges = True
        # Count the edges of the split chains. A triangle remains one face
        # even when an extra vertex divides one of its edges.
        euler = len(faces)
        for a, b, uses in chains(faces):
            euler -= 1
            if len(uses) == 1:
                boundary[a].append(b)
                boundary[b].append(a)
                fans[a].append((uses[0][0], uses[0][0]))
                fans[b].append((uses[0][0], uses[0][0]))
            elif len(uses) > 2:
                valid_edges = False
            i, sign = uses[0]
            for j, flag in uses[1:]:
                adjacent[i].append((j, flag == sign))
                adjacent[j].append((i, flag == sign))
                fans[a].append((i, j))
                fans[b].append((i, j))

        # Edge-connected shells stay distinct even if only a vertex is shared.
        self.shells = []
        self.orientable = True
        # Infer a consistent orientation even when individual stored faces are reversed.
        flip = [None]*len(faces)
        shell = [None]*len(faces)
        for start in range(len(faces)):
            if flip[start] is not None:
                continue
            group = []
            stack = [start]
            flip[start] = False
            while stack:
                i = stack.pop()
                shell[i] = start
                a, b, c = faces[i]
                group.append((a, c, b) if flip[i] else faces[i])
                for j, invert in adjacent[i]:
                    expected = flip[i] ^ invert
                    if flip[j] is None:
                        flip[j] = expected
                        stack.append(j)
                    elif flip[j] != expected:
                        self.orientable = False
            self.shells.append(group)
        del adjacent
        self.valid_boundaries = (valid_edges and all(len(v) <= 2 for v in boundary.values())
                                 and not interrupted(boundary))
        self.loops = sum(1 for _ in components(boundary))
        self.solid_incidence = valid_edges
        for links in fans.values():
            graph = defaultdict(list)
            for i, j in links:
                graph[i].append(j)
                graph[j].append(i)
            groups = [shell[group[0]] for group in components(graph)]
            # Separate fans at a point each contribute a vertex, even within one shell.
            euler += len(groups)
            # A vertex shared only between shells still permits a solid per shell.
            if len(set(groups)) < len(groups):
                self.solid_incidence = False
        self._handles = None
        if valid_edges and not boundary and self.orientable:
            self._handles = len(self.shells) - euler // 2

    @property
    def handles(self):
        require(self._handles is not None,
                "expected closed orientable shells with two triangles per edge")
        return self._handles

    @property
    def boundaries(self):
        require(self.valid_boundaries, "branched boundary or edge with more than two triangles")
        return self.loops

    @cached_property
    def solids(self):
        require(not self.loops and self.solid_incidence and self.orientable,
                "expected closed orientable shells")
        return [Solid(shell) for shell in self.shells]


class Solid:
    def __init__(self, faces):
        six = sum(dot(a, cross(b, c)) for a, b, c in faces)
        require(six, "shell encloses zero signed volume")
        self.volume = Q(abs(six), 6)
        self.faces = faces if six > 0 else [(a, c, b) for a, b, c in faces]
        self.box = bounds(p for f in faces for p in f)
        self.box_point = min(min(f) for f in faces)

    @cached_property
    def tree(self):
        return Tree(self.faces)


class Part:
    def __init__(self, faces, stored_peak):
        self.faces = faces
        self.stored_peak = stored_peak
        self.box = bounds(p for face in faces for p in face)
        self._sections = {}

    def section(self, axis, at):
        if (axis, at) not in self._sections:
            self._sections[axis, at] = section(self.solids, axis, at)
        return self._sections[axis, at]

    @cached_property
    def topology(self):
        return Topology(self.faces)

    @property
    def solids(self):
        return self.topology.solids
