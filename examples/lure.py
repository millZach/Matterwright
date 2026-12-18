"""A wind lure: an asymmetric twisted horn, a warped open vane, and a floating skewed pod."""

from matterwright import Scene


def build(project=".matterwright"):
    scene = Scene(units="cm", project=project)
    horn = scene.net(
        points=[
            [1.7, -0.2, 0], [0.5, 1.9, 0], [-1.8, 1.3, 0], [-2.1, -1.1, 0], [0.3, -1.8, 0],
            [2.1, 0.1, 2.5], [0.9, 1.4, 2.5], [-0.8, 0.9, 2.5], [-1.0, -1.3, 2.5], [1.1, -1.7, 2.5],
            [2.6, 1.2, 5.2], [1.5, 1.8, 5.2], [0.4, 1.3, 5.2], [0.6, -0.3, 5.2], [2.2, -0.2, 5.2],
            [3.3, 2.4, 7.6], [2.5, 2.7, 7.6], [2.0, 2.1, 7.6], [2.3, 1.3, 7.6], [3.2, 1.5, 7.6],
            [3.9, 2.6, 9.2],
        ],
        columns=5,
        closed=True,
        start="flat",
        end="point",
    )
    vane = scene.net(
        points=[
            [-5.8, 2.0, 2.2], [-4.5, 2.6, 2.0], [-3.4, 3.6, 2.5], [-2.7, 4.9, 3.1],
            [-6.3, 2.3, 4.3], [-4.8, 3.1, 4.0], [-3.5, 4.2, 4.4], [-2.6, 5.4, 5.1],
            [-5.5, 1.8, 6.6], [-4.1, 2.8, 6.2], [-3.0, 4.0, 6.4], [-2.4, 5.1, 7.0],
            [-5.9, 1.2, 8.1], [-3.2, 4.6, 8.3],
        ],
        columns=4,
        rows=3,
        faces=[[8, 9, 12], [10, 11, 13]],
    )
    pod = scene.net(
        points=[
            [4.4, -3.9, 0.6],
            [6.3, -3.6, 2.4], [5.4, -2.2, 2.8], [4.0, -2.6, 2.6], [3.9, -4.3, 2.2], [5.6, -4.6, 2.3],
            [5.5, -2.9, 4.9],
        ],
        columns=5,
        closed=True,
        start="point",
        end="point",
    )
    scene.part("horn", horn)
    scene.part("vane", vane)
    scene.part("pod", pod)
    return scene


if __name__ == "__main__":
    print(build().run().id)
