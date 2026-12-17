"""Exact planar sections and a sweep of projected face patches for radial error."""

from collections import defaultdict
from fractions import Fraction as Q
from functools import cmp_to_key
from itertools import chain

from geometry import (bounds, box_distance, clip, cross, cut, dot, edges, mix, norm2,
                      point_edge, point_face, polygon_edges, require, sqrt_bounds, sub)


def vector(a, b):
    return b[0]-a[0], b[1]-a[1]


def det(u, v):
    return u[0]*v[1] - u[1]*v[0]


def side(a, b, p):
    return det(vector(a, b), vector(a, p))


def intersections(a, b, c, d):
    u, v, w = vector(a, b), vector(c, d), vector(a, c)
    n = det(u, v)
    if n:
        s, t = Q(det(w, v), n), Q(det(w, u), n)
        if 0 <= s <= 1 and 0 <= t <= 1:
            yield mix(a, b, s)
    elif not det(w, u):
        x, y = max(min(a, b), min(c, d)), min(max(a, b), max(c, d))
        if x <= y:
            yield x
            if x != y:
                yield y


def winding(p, segments):
    x, y = p
    number = 0
    for a, b in segments:
        if a[1] <= y < b[1] and side(a, b, p) > 0:
            number += 1
        if b[1] <= y < a[1] and side(a, b, p) < 0:
            number -= 1
    return number


def rays(u, v):
    """Order counterclockwise from the positive first coordinate."""
    left = u[1] < 0 or (not u[1] and u[0] < 0)
    right = v[1] < 0 or (not v[1] and v[0] < 0)
    return left-right if left != right else -det(u, v)


def loops(boundary):
    outgoing = defaultdict(list)
    for a, b in boundary:
        outgoing[a].append(b)
    pending = set(boundary)
    result = {"inner": [], "outer": []}
    while pending:
        start = a, b = next(iter(pending))
        loop = []
        while True:
            require((a, b) in pending, "unresolved section junction")
            pending.remove((a, b))
            loop.append((a, b))
            options = outgoing[b]
            require(options, "open section contour")
            if len(options) == 1:
                c = options[0]
            else:
                # Follow the filled region on the left through a point tangency.
                order = sorted(options + [a], key=cmp_to_key(
                    lambda p, q: rays(vector(b, p), vector(b, q))))
                c = order[order.index(a)-1]
            a, b = b, c
            if (a, b) == start:
                break
        twice = sum(det(a, b) for a, b in loop)
        if twice:
            result["outer" if twice > 0 else "inner"].append(loop)
    return result


def arrangement(layers):
    """Union the filled one-sided limits. Split at all intersections first."""
    segments = sorted({tuple(sorted(edge)) for layer in layers for edge in layer})
    cuts = {s: set(s) for s in segments}
    active = []
    for a, b in segments:
        active = [(c, d) for c, d in active if d[0] >= a[0]]
        for c, d in active:
            if max(a[1], b[1]) < min(c[1], d[1]) or min(a[1], b[1]) > max(c[1], d[1]):
                continue
            for p in intersections(a, b, c, d):
                cuts[a, b].add(p)
                cuts[c, d].add(p)
        active.append((a, b))

    split = []
    for layer in layers:
        fragments = {}
        for (a, b), face in layer.items():
            points = sorted(cuts[min(a, b), max(a, b)], reverse=b < a)
            for u, v in zip(points, points[1:]):
                if (v, u) in fragments:
                    del fragments[v, u]
                else:
                    fragments[u, v] = face
        if fragments and fragments.keys() not in [s.keys() for s in split]:
            split.append(fragments)
    if len(split) <= 1:
        return split[0] if split else {}
    boundary = {}
    for layer in split:
        for (a, b), face in layer.items():
            midpoint = mix(a, b, Q(1, 2))
            if all((a, b) in other or ((b, a) not in other and not winding(midpoint, other))
                   for other in split):
                boundary[a, b] = face
    return boundary


def section(solids, axis, at):
    groups = [s.faces for s in solids if s.box[0][axis] <= at <= s.box[1][axis]]
    return slice_faces(groups, axis, at)[0]


def slice_faces(groups, axis, at, *, embedded=False):
    # Each closed shell contributes its filled section. Nested solids form a union.
    layers = []
    level = False
    for faces in groups:
        above, below = {}, {}
        for face in faces:
            heights = [p[axis]-at for p in face]
            lo, hi = min(heights), max(heights)
            if lo > 0 or hi < 0 or lo == hi:
                continue
            level |= 0 in heights
            poly = cut(face, lambda p: p[axis]-at if hi > 0 else at-p[axis])
            for p, q in polygon_edges(poly):
                if p[axis] == q[axis] == at and p != q:
                    a, b = ((r[(axis+1) % 3], r[(axis+2) % 3]) for r in (p, q))
                    if hi > 0:
                        above[a, b] = face
                    if lo < 0:
                        below[(a, b) if hi > 0 else (b, a)] = face
        if above:
            layers.append(above)
        if below and below.keys() != above.keys():
            layers.append(below)
    # Only the radial sweep has already ruled out crossings within one shell.
    # Else split even a lone contour at intersections so loops can detect bad junctions.
    if embedded and not level and len(layers) == 1:
        boundary = layers[0]
    else:
        boundary = arrangement(layers)
    return loops(boundary), boundary


def occupied(contours, outlines):
    holes = contours["inner"]
    if not holes:
        return 0
    rings = holes + contours["outer"]
    # Among nested loops the smallest enclosing loop decides whether this is
    # a hole, an island of material, or a hole through that island.
    order = sorted(range(len(rings)), key=lambda i: abs(sum(det(a, b) for a, b in rings[i])))
    counts = [0]*len(holes)
    for outline in outlines:
        if any(any(intersections(a, b, c, d))
               for ring in rings for a, b in ring for c, d in outline):
            continue
        for i in order:
            if winding(outline[0][0], rings[i]):
                if i < len(holes):
                    counts[i] += 1
                break
    return counts.count(1)


def partitions(face, others):
    """Partition a face along possible changes of solid coverage.

    Only planes of nearby faces can cut it. Coplanar neighbors can change
    coverage along their edges. Extra cuts inside or outside a solid are safe.
    """
    a, b, c = face
    normal = cross(sub(b, a), sub(c, a))
    box = bounds(face)
    for solid in others:
        if box_distance(solid.box, box):
            continue
        for other in solid.tree.nearby(box, 0):
            if box_distance(bounds(other), box):
                continue
            u, v, w = other
            n = cross(sub(v, u), sub(w, u))
            heights = [dot(normal, sub(p, a)) for p in other]
            if min(heights) <= 0 <= max(heights):
                if any(heights):
                    yield u, n
                else:
                    for p, q in edges(other):
                        yield p, cross(n, sub(q, p))


def patches(face, others):
    polys = [face]
    for origin, n in partitions(face, others):
        def signed(p):
            return dot(n, sub(p, origin))

        updated = []
        for poly in polys:
            signs = list(map(signed, poly))
            if min(signs) < 0 < max(signs):
                updated.extend([cut(poly, signed), cut(poly, lambda p: -signed(p))])
            else:
                updated.append(poly)
        polys = updated
    for poly in polys:
        for i in range(2, len(poly)):
            yield poly[0], poly[i-1], poly[i]


def crossing(f, g):
    """A shared vertex or a common (possibly split) edge is legitimate.

    A positive length of intersection through a face interior could create
    untracked section events within one purported solid shell.
    """
    def normal(face):
        a, b, c = face
        return cross(sub(b, a), sub(c, a))

    n, m = normal(f), normal(g)
    u = [dot(m, sub(p, g[0])) for p in f]
    v = [dot(n, sub(p, f[0])) for p in g]
    if min(u) > 0 or max(u) < 0 or min(v) > 0 or max(v) < 0:
        return False
    if not any(u):
        # Coplanar interiors overlap iff no projected edge separates them.
        for base, other, axis in ((f, g, n), (g, f, m)):
            for a, b in edges(base):
                inward = cross(axis, sub(b, a))
                if all(dot(inward, sub(p, a)) <= 0 for p in other):
                    return False
        return True
    if not (min(u) < 0 < max(u) or min(v) < 0 < max(v)):
        return False
    direction = cross(n, m)

    def span(face, heights):
        coords = [dot(direction, p) for p in face]
        points = [t for t, h in zip(coords, heights) if h == 0]
        for i in range(3):
            a, b = heights[i-1], heights[i]
            if a*b < 0:
                points.append(Q(a*coords[i] - b*coords[i-1], a-b))
        return min(points), max(points)

    a, b = span(f, u)
    c, d = span(g, v)
    return max(a, c) < min(b, d)


def sweep(solids, axis):
    # Partition first so a contour cannot change shells unnoticed inside a slab.
    starts, ends = defaultdict(list), defaultdict(list)
    for i, solid in enumerate(solids):
        others = [s for s in solids if s is not solid and not box_distance(s.box, solid.box)]
        for f in solid.faces:
            box = bounds(f)
            for g in solid.tree.nearby(box, 0):
                if f < g and not box_distance(box, bounds(g)):
                    require(not crossing(f, g), "self-intersection in radial sweep")
            for face in patches(f, others) if others else [f]:
                heights = [p[axis] for p in face]
                lo, hi = min(heights), max(heights)
                if lo < hi:
                    starts[lo].append((i, face))
                    ends[hi].append((i, face))

    levels = sorted(starts.keys() | ends.keys())
    require(len(levels) > 1, "empty axial span")
    active = [set() for _ in solids]
    for low, high in zip(levels, levels[1:]):
        for i, f in starts[low]:
            active[i].add(f)
        if low != levels[0]:
            yield low, low, active
        for i, f in ends[low]:
            active[i].remove(f)
        yield low, high, active


def radial(solids, axis, select, radius):
    """A section edge sweeps a whole triangular or trapezoidal face patch.

    Between events the incidence and nesting of disjoint embedded surfaces
    are fixed. Project each such patch to find its two radial extrema, including
    the limiting chords. Also check the actual sections at interior events.
    """
    zero = (0, 0, 0)
    least, most = None, 0
    for low, high, active in sweep(solids, axis):
        if low == high:
            contours, _ = slice_faces(active, axis, low, embedded=True)
            chosen = contours[select]
            require(chosen, "empty selected contour at an interior section")
            for a, b in chain.from_iterable(chosen):
                least = min(least, point_edge(zero, (*a, 0), (*b, 0)))
                most = max(most, norm2((*a, 0)))
            continue
        contours, sources = slice_faces(active, axis, Q(low+high, 2), embedded=True)
        chosen = contours[select]
        require(chosen, "empty selected contour between section events")
        selected = (sources[e] for e in chain.from_iterable(chosen))
        for patch in clip(selected, {axis: (low, high)}):
            projected = tuple((p[(axis+1) % 3], p[(axis+2) % 3], 0) for p in patch)
            d = point_face(zero, projected)
            least = d if least is None else min(least, d)
            most = max(most, *map(norm2, projected))
    a, b = sqrt_bounds(least)
    c, d = sqrt_bounds(most)
    return max(0, radius-b, c-radius), max(radius-a, d-radius)
