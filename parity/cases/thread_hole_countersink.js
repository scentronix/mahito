// The thread of a tapped hole that is not told how long goes 10 mm below its countersink as well.
box(0, 0, 3, 3, "25 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures, input = holes.createCountersinkInput(value("8.5 mm"), value("16 mm"), value("90 deg"))
input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(1.5, 1.5, 2.5))))
input.setDistanceExtent(value("20 mm"))
input.setToTappedHole(screw("M10x1.5", "6H", true))
const own = holes.add(input).thread
return { length: own.threadLength.value, offset: own.threadOffset.value, bodies: measure() }