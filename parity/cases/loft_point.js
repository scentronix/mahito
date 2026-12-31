// To a point, that is a sharp tip or one that is level with its sketch, also off to a side.
const tip = (weight) => (i, made) => made.at(-1).setPointTangentEndCondition(value(weight))
loft([rectAt(0, 2), pointAt(4, 1, 0.5)]); loft([circleAt(0, 2, 10), pointAt(4, 10)])
loft([rectAt(0, 2, 2, 20), pointAt(4, 21, 0.5)], NEW, tip("1")); loft([circleAt(0, 2, 30), pointAt(4, 31)], NEW, tip("1"))
loft([circleAt(0, 2, 40), pointAt(4, 40)], NEW, tip("2")); loft([rectAt(0, 2, 1, 50), pointAt(4, 50)], NEW, tip("1"))
loft([rectAt(0, 2, 2, 60), rectAt(2, 1.5, 1.5, 60), pointAt(4, 60)]); loft([circleAt(0, 2, 70), circleAt(2, 1.5, 70), pointAt(4, 70)])
loft([circleAt(0, 2, 80), circleAt(2, 1.5, 80), pointAt(4, 80)], NEW, tip("1"))
return measure()
