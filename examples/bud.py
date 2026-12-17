"""A folded flower bud leaning away from its stem."""

from matterwright import Scene


def build(project=".matterwright"):
    scene = Scene(units="cm", project=project)
    base = scene.box(size=[4, 3, 3])
    neck = base.extrude_faces(group="z_max", distance=2)
    tip = neck.move_faces(group="z_max", factors=[0.3, 0.5, 1], offset=[1.4, -0.5, 0.6])
    petals = tip.subdivide(levels=3)
    stem = scene.cylinder(bottom_radius=0.16, top_radius=0.26, height=3).translate(
        offset=[0, 0, -2.5]
    )
    scene.part("petals", petals)
    scene.part("stem", stem)
    return scene


if __name__ == "__main__":
    print(build().run().id)
