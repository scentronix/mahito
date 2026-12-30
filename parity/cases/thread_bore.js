// A thread on the wall of a hole that was cut, and of one that was drilled: its tip stays or moves.
box(0, 0, 6, 3, "20 mm")
rod(1.5, 1.5, 0.425, "20 mm", CUT)
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures, input = holes.createSimpleInput(value("6.8 mm"))
input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(4.5, 1.5, 2)))); input.setDistanceExtent(value("12 mm")); holes.add(input)
thread(barrel(body(), 0.425), screw("M10x1.5", "6H", true))
thread(barrel(body(), 0.34), screw("M8x1.25", "6H", true))
return measure()