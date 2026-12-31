// Which way the circles of a loft run when it goes down, starts at a point, stands on another body or is mirrored.
loft([circleAt(0, 2), circleAt(-3, 1)]); loft([circleAt(0, 2, 10), circleAt(-3, 1, 10), circleAt(-6, 1.5, 10)]); loft([circleAt(0, 2, 20), pointAt(-4, 20)])
loft([pointAt(0, 30), circleAt(4, 2, 30)]); loft([pointAt(4, 40), circleAt(0, 2, 40)])
loft([circleAt(0, 2, 50), pointAt(-4, 50)], NEW, (i, made) => made[1].setPointTangentEndCondition(value("1")))
rod(60, 0, 2, "10 mm"); loft([body(root.bRepBodies.count - 1).faces.toArray().find((f) => isPlane(f) && f.centroid.z < 0.1), circleAt(-3, 1, 60)])
rod(70, 0, 2, "10 mm"); loft([circleAt(4, 1, 70), circleAt(1, 2, 70)], JOIN)
rod(80, 0, 2, "10 mm"); loft([circleAt(1, 2, 80), circleAt(3, 1, 80), circleAt(6, 1.5, 80)], JOIN)
const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([loft([circleAt(0, 2, -10), circleAt(3, 1, -10)])]), XY))
return measure().sort((a, b) => a.centre[0] - b.centre[0] + (a.centre[2] - b.centre[2]) / 100)
