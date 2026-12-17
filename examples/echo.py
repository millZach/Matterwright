"""An open folded membrane catches a sound and holds its bead in midair."""

from matterwright import Scene


def build(project=".matterwright"):
    scene = Scene(project=project)
    wing = scene.mesh(
        vertices=[[-3, -1, 1], [0, -2, 0], [3, -1, 1], [-2, 2, 2], [0, 1, 0.5], [2, 2, 2]],
        faces=[[0, 1, 4, 3], [1, 2, 5, 4]],
    )
    bead = scene.sphere(radius=0.55, segments=12, rings=6).translate(offset=[0, 0, 3])
    scene.part("membrane", wing)
    scene.part("echo", bead)
    return scene


if __name__ == "__main__":
    print(build().run().id)
