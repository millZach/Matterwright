"""Run with blender -b --factory-startup --python-exit-code 1 --python make_fixtures.py."""

import json
from pathlib import Path

import bpy


def geometry(mesh):
    weights = mesh.attributes.get("crease_edge")
    return {
        "vertices": [v.co[:] for v in mesh.vertices],
        "faces": [f.vertices[:] for f in mesh.polygons],
        "creases": [
            {"edge": e.vertices[:], "sharpness": weights.data[e.index].value}
            for e in mesh.edges if weights and weights.data[e.index].value
        ],
    }


def fixture(name, cage, levels, *, preserve=False, limit=True, creases=None):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(cage[0], [], cage[1])
    assert not mesh.validate()
    if creases:
        weights = mesh.attributes.new("crease_edge", "FLOAT", "EDGE")
        for e in mesh.edges:
            weights.data[e.index].value = creases.get(tuple(sorted(e.vertices)), 0)
        mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bpy.context.view_layer.objects.active = obj
    modifier = obj.modifiers.new("Surface", "SUBSURF")
    assert modifier.subdivision_type == "CATMULL_CLARK" and modifier.use_creases
    assert modifier.boundary_smooth == "ALL" and modifier.use_limit_surface
    modifier.levels = levels
    if preserve:
        modifier.boundary_smooth = "PRESERVE_CORNERS"
    if not limit:
        modifier.use_limit_surface = False
    data = {
        "blender": bpy.app.version_string,
        "quality": modifier.quality,
        "levels": modifier.levels,
        "boundary": modifier.boundary_smooth.lower(),
        "limit_surface": modifier.use_limit_surface,
        "cage": geometry(mesh),
    }
    assert bpy.ops.object.modifier_apply(modifier=modifier.name) == {"FINISHED"}
    data["result"] = geometry(obj.data)
    path = Path(__file__).with_name(name + ".json")
    path.write_text(json.dumps(data, separators=(",", ":"), allow_nan=False) + "\n",
                    encoding="utf-8", newline="\n")
    bpy.data.objects.remove(obj, do_unlink=True)


cube = (
    [(-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1),
     (-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)],
    [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
     (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)],
)
fixture("cube", cube, 1)
fixture("cube_fine", cube, 3)
rim = {(4, 5): 1, (5, 6): 1, (6, 7): 0.5, (4, 7): 0.25, (0, 4): 0.75}
fixture("creased", cube, 2, creases=rim)
fixture("creased_coarse", cube, 1, creases=rim)
fixture("creased_control", cube, 3, limit=False, creases=rim)

grid = (
    [(x, y, 0.25 * x * (y - 1)) for y in range(3) for x in range(4)],
    [(i, i + 1, i + 5, i + 4) for i in (0, 1, 2, 4, 5, 6)],
)
fixture("grid", grid, 2)
strip = (
    [(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 1, 0), (1, 1, 0),
     (2, 1, 0.5), (1, 2, 1), (2, 2, 1)],
    [(0, 1, 4, 3), (1, 2, 5, 4), (4, 5, 7, 6)],
)
fixture("strip", strip, 3)
fixture("strip_corners", strip, 3, preserve=True)
fixture("strip_control", strip, 2, preserve=True, limit=False)

mixed = (
    [(0, 0, 0), (1, 0, 0), (1, 1, 0.4), (0, 1, 0), (-1, 0.5, 0.3),
     (2, -0.2, -0.1), (2.5, 0.4, 0.5), (2, 1, 0.8)],
    [(0, 1, 2, 3), (0, 3, 4), (2, 1, 5, 6, 7)],
)
fixture("mixed", mixed, 2)
fixture("mixed_control", mixed, 3, limit=False)
pyramid = (
    [(0, 0, 0), (2, 0, 0), (3, 2, 0), (1, 3, 0), (-1, 1, 0), (1, 1, 3)],
    [(4, 3, 2, 1, 0)] + [(i, (i + 1) % 5, 5) for i in range(5)],
)
fixture("valences", pyramid, 3)
fixture("shells", (
    cube[0] + [(x + 4, y, z) for x, y, z in pyramid[0]],
    cube[1] + [tuple(i + 8 for i in f) for f in pyramid[1]],
), 2)
fixture("asymmetric", (
    [(-0.8, -1.7, -1.3), (1.9, -1.2, -0.4), (1.1, 0.7, -0.9), (-0.7, 2, -1),
     (-1.5, -0.8, 0.9), (0.1, -2.1, 0.6), (0.9, 1.3, 1.1), (-1.9, 0.8, 2.4)],
    cube[1],
), 3)
