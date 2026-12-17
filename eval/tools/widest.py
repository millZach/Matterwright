"""Exact transverse extents of a union of clipped triangle surfaces."""

from fractions import Fraction as Q
from itertools import pairwise

from geometry import clip, edges, mix, require


def at(a, b, t):
    """Point at station t on a projected edge with increasing stations."""
    if t == a[0]:
        return a
    if t == b[0]:
        return b
    return t, a[1] + Q((b[1]-a[1]) * (t-a[0]), b[0]-a[0])


def merge(left, right, choose):
    """Merge two envelopes. Pieces have disjoint interiors but may jump at a join."""
    _, last = left[-1]
    start, _ = right[0]
    if last[0] <= start[0]:
        return left + right
    result = []
    first, second = iter(left), iter(right)
    p, q = next(first), next(second)
    while p and q:
        if p[0][0] > q[0][0]:
            first, second, p, q = second, first, q, p
        (a, b), (c, d) = p, q
        if b[0] <= c[0]:
            result.append(p)
            p = next(first, None)
            continue
        if a[0] < c[0]:
            start = at(a, b, c[0])
            result.append((a, start))
            a = start

        # On the common interval the two lines can change order only once.
        end = min(b[0], d[0])
        u, v = at(a, b, end), at(c, d, end)
        before, after = a[1]-c[1], u[1]-v[1]
        start, finish = choose(a, c), choose(u, v)
        if before * after < 0:
            cross = mix(a, u, Q(before, before-after))
            result.extend(((start, cross), (cross, finish)))
        else:
            result.append((start, finish))
        p = (u, b) if end < b[0] else next(first, None)
        q = (v, d) if end < d[0] else next(second, None)
    if q:
        p, first = q, second
    if p:
        result.append(p)
        result.extend(first)
    return result


def envelope(segments, choose):
    def build(i, j):
        if j-i <= 1:
            return segments[i:j]
        mid = (i+j)//2
        return merge(build(i, mid), build(mid, j), choose)

    return build(0, len(segments))


def limits(chain, levels):
    """One-sided values on each interval, including at discontinuities.

    The levels must include every end of every piece in the chain, so a piece
    spans whole intervals and at most one piece ends at each level.
    """
    pieces = iter(chain)
    edge = next(pieces, None)
    for t, end in pairwise(levels):
        if edge and edge[1][0] <= t:
            edge = next(pieces, None)
        if edge and edge[0][0] <= t:
            yield at(*edge, t)[1], at(*edge, end)[1]
        else:
            yield None


def sections(parts, plane, axis, region):
    # A slice reaches its extrema on triangle edges. Keep actual point values
    # separately so even a triangle lying in a single station contributes.
    events, segments = {}, set()

    def include(t, x):
        lo, hi = events.get(t, (x, x))
        events[t] = min(lo, x), max(hi, x)

    for part in parts:
        for face in clip(part.faces, region):
            projected = [(p[plane], p[axis]) for p in face]
            for a, b in edges(projected):
                include(*a)
                if a[0] != b[0]:
                    segments.add((a, b) if a[0] < b[0] else (b, a))
    require(events, "empty section selection")
    segments = sorted(segments)
    lower, upper = envelope(segments, min), envelope(segments, max)
    for chain in (lower, upper):
        for a, b in chain:
            include(*a)
            include(*b)
    levels = sorted(events)
    for (t, end), low, high in zip(pairwise(levels), limits(lower, levels), limits(upper, levels)):
        if low is None:
            continue
        low_start, low_end = low
        high_start, high_end = high
        # Both ends are existing events, so this widens them without adding stations.
        include(t, low_start)
        include(t, high_start)
        include(end, low_end)
        include(end, high_end)
        # Width is affine. Only a constant interval can maximize it away
        # from events. At a global maximum closedness preserves both ends.
        if high_start-low_start == high_end-low_end:
            yield (high_start-low_start, (t, Q(low_start+high_start, 2)),
                   (end, Q(low_end+high_end, 2)))
    for t, (lo, hi) in events.items():
        midpoint = (t, Q(lo+hi, 2))
        yield hi-lo, midpoint, midpoint


def widest(parts, plane, axis, region):
    width, stations = -1, []
    for span, a, b in sections(parts, plane, axis, region):
        if span > width:
            width, stations = span, []
        if span == width:
            stations.append((a, b))
    return width, stations


def lowest(stations):
    """The lowest of the maximizing stations, so that a report is repeatable."""
    return min(a[0] for a, b in stations)


def closest(stations, center):
    """Minimize the absolute midpoint offset only on maximizing stations.

    Returns the offset and the lowest station that attains it.
    """
    def candidates():
        for a, b in stations:
            u, v = a[1]-center, b[1]-center
            yield abs(u), a[0]
            yield abs(v), b[0]
            if u*v < 0:
                yield 0, mix(a, b, Q(u, u-v))[0]
    return min(candidates())
