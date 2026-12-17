"""Bound distances using exact closest features and convex triangle patches."""

import heapq
from fractions import Fraction as Q
from functools import lru_cache
from itertools import count

from geometry import (Tree, Undefined, bounds, box_distance, cross, cut, dot, edges,
                      face_distance, mix, norm2, point_face, sub)


def inside(p, solid):
    """Parity in a generic direction. Only used after excluding surface contact."""
    if any(x < a or x > b for x, a, b in zip(p, *solid.box)):
        return False
    for k in range(64):
        direction = (1, k, k*k)
        hits = 0
        for a, b, c in solid.faces:
            u, v = sub(b, a), sub(c, a)
            n, w = cross(u, v), sub(p, a)
            den, side = dot(direction, n), dot(w, n)
            if not den:
                if not side:
                    break
                continue
            if side*den >= 0:
                continue
            s = dot(direction, cross(w, v))
            t = dot(direction, cross(u, w))
            signs = (s*den, t*den, (den-s-t)*den)
            if min(signs) == 0:
                break
            if min(signs) > 0:
                hits += 1
        else:
            return bool(hits % 2)
    raise Undefined("could not isolate a ray away from shell edges")


def gap2(left, right, contact_only=False):
    """Solid distance squared. A positive surface distance still allows containment."""
    lower = box_distance(left.box, right.box)
    if lower and contact_only:
        return lower
    best = norm2(sub(left.box_point, right.box_point))
    if lower:
        # Parallel support faces often attain the box bound at a shared projection.
        axis = next(i for i in range(3) if left.box[1][i] < right.box[0][i]
                    or right.box[1][i] < left.box[0][i])
        side = int(left.box[1][axis] < right.box[0][axis])
        p = min(p for f in left.faces for p in f if p[axis] == left.box[side][axis])
        q = min(p for f in right.faces for p in f if p[axis] == right.box[1-side][axis])
        best = min(best, norm2(sub(p, q)))
    if best == lower:
        return best
    serial = count()
    queue = [(lower, next(serial), left.tree, right.tree)]
    while queue:
        d, _, a, b = heapq.heappop(queue)
        if d >= best or (contact_only and d):
            break
        if a.children or b.children:
            if not a.children or (b.children and
                                  norm2(sub(*a.box)) < norm2(sub(*b.box))):
                a, b = b, a
            for child in a.children:
                bound = box_distance(child.box, b.box)
                if bound < best and (not contact_only or not bound):
                    heapq.heappush(queue, (bound, next(serial), child, b))
        else:
            for f in a.faces:
                box = bounds(f)
                for g in b.faces:
                    bound = box_distance(box, bounds(g))
                    if bound < best and (not contact_only or not bound):
                        best = min(best, face_distance(f, g))
                        if best == lower:
                            return best
    if not lower and (inside(left.box_point, right) or inside(right.box_point, left)):
        return 0
    return best


def projections_cover(face, tree, limit):
    """Subtract prisms projecting into target triangles within a squared distance.

    The uncovered fragments stay convex. The test may give up, in which case
    the caller can still subdivide. In particular this proves zero distance
    across different planar triangulations without an infinite refinement.
    """
    pending = [face]
    for i, target in enumerate(tree.nearby(bounds(face), limit)):
        if i >= 128 or len(pending) > 128:
            return False
        a, b, c = target
        n = cross(sub(b, a), sub(c, a))
        if not any(n) or any(dot(n, sub(p, a))**2 > limit*norm2(n) for p in face):
            continue
        rest = []
        for poly in pending:
            for u, v in edges(target):
                inward = cross(n, sub(v, u))

                def side(p):
                    return dot(sub(p, u), inward)

                if any(side(p) < 0 for p in poly):
                    rest.append(cut(poly, lambda p: -side(p)))
                poly = cut(poly, side)
                if not poly:
                    break
        if not rest:
            return True
        pending = rest
    return False


def canonical(faces):
    return sorted(tuple(sorted(f)) for f in faces)


def hausdorff2(left, right, limits):
    """Enclose the squared symmetric Hausdorff distance in common grid units."""
    a, b = canonical(left), canonical(right)
    if a == b:
        return 0, 0
    boxes = [bounds(p for f in faces for p in f) for faces in (a, b)]
    # Each coordinate extremum is 1-Lipschitz. Any bijection of triangles
    # gives a valid upper bound by transporting barycentric coordinates.
    lo = max((x-y)**2 for l, r in zip(*boxes) for x, y in zip(l, r))
    hi = norm2(sub(*bounds(p for box in boxes for p in box)))
    if len(a) == len(b):
        hi = min(hi, max(norm2(sub(p, q)) for f, g in zip(a, b) for p, q in zip(f, g)))
        if hi == lo:
            return lo, hi

    @lru_cache(maxsize=65536)
    def nearest(tree, p):
        return tree.nearest(p)

    queue = []
    serial = count()

    def assess(f, tree, parent_upper):
        nonlocal lo
        probes = [nearest(tree, p) for p in f]
        lo = max(lo, *(d for d, _ in probes))
        if parent_upper <= lo:
            return
        # Distance to a *single* convex target is convex on the entire patch.
        upper = min(parent_upper, *(max(point_face(p, g) for p in f)
                              for g in {g for _, g in probes}))
        if upper <= lo:
            return
        if projections_cover(f, tree, lo):
            return
        heapq.heappush(queue, (-upper, next(serial), f, tree))

    for src, dst in ((a, b), (b, a)):
        remaining = sorted(set(src).difference(dst))
        if remaining:
            tree = Tree(dst)
            for f in remaining:
                assess(f, tree, hi)

    low, high = limits
    for _ in range(12000):
        top = max(lo, -queue[0][0]) if queue else lo
        if top == lo or lo > high or top < low or (low <= lo and top <= high):
            return lo, top
        neg, _, f, tree = heapq.heappop(queue)
        # Try the acceptance threshold before bisecting difficult seams.
        if lo <= high < top and projections_cover(f, tree, high):
            heapq.heappush(queue, (-high, next(serial), f, tree))
            continue
        a, b, c = max((f, f[1:]+f[:1], f[2:]+f[:2]),
                      key=lambda t: norm2(sub(t[0], t[1])))
        m = mix(a, b, Q(1, 2))
        assess((a, m, c), tree, -neg)
        assess((m, b, c), tree, -neg)
    return lo, max(lo, -queue[0][0]) if queue else lo
