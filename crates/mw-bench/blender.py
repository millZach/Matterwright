"""Headless worker. Only messages with the prefix belong to this protocol."""
from array import array
import json
import sys

import bpy


def reply(value):
    print("MW_BENCH " + json.dumps(value, allow_nan=False), flush=True)


def mesh_object(name, vertices, faces):
    data = bpy.data.meshes.new(name)
    data.from_pydata(vertices, [], faces)
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def box(name, x, y, z, center=0):
    vertices = [(sx*x/2, sy*y/2, center+sz*z/2)
                for sz in (-1, 1)
                for sx, sy in [(-1,-1), (1,-1), (1,1), (-1,1)]]
    return mesh_object(name, vertices, [
        (0,3,2,1), (4,5,6,7), (0,1,5,4), (1,2,6,5), (2,3,7,6), (3,0,4,7)])


def gauge(widths):
    frame = box("frame", 48, 32, 6)
    window = box("window", 22, 14, 12)
    window.hide_set(True)
    cut = frame.modifiers.new("window", "BOOLEAN")
    cut.operation = "DIFFERENCE"
    cut.solver = "MANIFOLD"
    cut.object = window
    grip = box("grip", widths[0], 6, 12, 11)

    def edit(index):
        for v in grip.data.vertices:
            v.co.x = (0.5 if v.co.x > 0 else -0.5) * widths[index]
        grip.data.update()

    return [frame, box("plug", 21.6, 13.6, 10), grip], edit


def cages(cage, places, levels, selective):
    objects = []
    for i, (dx, dy, dz) in enumerate(places):
        points = [(x+dx, y+dy, z+dz) for x, y, z in cage["vertices"]]
        obj = mesh_object(f"p{i}", points, cage["faces"])
        sub = obj.modifiers.new("surface", "SUBSURF")
        sub.subdivision_type = "CATMULL_CLARK"
        sub.use_limit_surface = True
        sub.boundary_smooth = "ALL"
        sub.quality = 3
        sub.levels = 0 if selective and i else levels
        objects.append(obj)
    cap = {v for f in cage["cap"] for v in cage["faces"][f]}

    def edit(index):
        data = objects[0].data
        for v in cap:
            data.vertices[v].co = tuple(a+b for a, b in
                                        zip(cage["vertices"][v], cage["offset"]))
        data.update()

    return objects, edit


def evaluate(objects, copy_mesh, dump):
    graph = bpy.context.evaluated_depsgraph_get()
    result = {}
    for obj in objects:
        evaluated = obj.evaluated_get(graph)
        mesh = evaluated.to_mesh() if copy_mesh else evaluated.data
        try:
            result[obj.name] = [len(mesh.vertices), len(mesh.polygons)]
            if dump:
                xyz = array("f", [0]) * (3 * len(mesh.vertices))
                mesh.vertices.foreach_get("co", xyz)
                if sys.byteorder == "big":
                    xyz.byteswap()
                with open(obj.name + ".xyz", "wb") as dest:
                    xyz.tofile(dest)
                if obj.name == "frame":
                    # The two Boolean solvers may tessellate a flat wall differently.
                    result["walls"] = [list(p.vertices) for p in mesh.polygons]
        finally:
            if copy_mesh:
                evaluated.to_mesh_clear()
    return result


bpy.data.batch_remove(list(bpy.data.objects))
bpy.context.view_layer.update()
reply(bpy.app.version_string)
for line in sys.stdin:
    msg = json.loads(line)
    if "build" in msg:
        copy_mesh = msg["copy"]
        build = msg["build"]
        objects, edit = gauge(**build) if "widths" in build else cages(**build)
    elif "edit" in msg:
        edit(msg["edit"])
    reply(evaluate(objects, copy_mesh, "dump" in msg))
