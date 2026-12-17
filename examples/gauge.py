"""Leave 0.20 mm (+/- 0.01 mm) on each side of the plug."""

from matterwright import Scene


def build(project=".matterwright"):
    scene = Scene(units="mm", project=project)
    blank = scene.box(size=[48, 32, 6])
    window = scene.box(size=[22, 14, 12])
    frame = blank.difference(window)
    plug = scene.box(size=[21.6, 13.6, 10])
    grip = scene.box(size=[8, 6, 12]).translate(offset=[0, 0, 11])
    scene.part("frame", frame)
    scene.part("plug", plug)
    scene.part("grip", grip)
    return scene


if __name__ == "__main__":
    print(build().run().id)
