box(0, 0, 9, 3, "20 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
const at = (x) => s.sketchPoints.add(s.modelToSketchSpace(point(x, 1.5, 2)))
const add = (input, x, depth) => { input.setPositionBySketchPoint(at(x)); input.setDistanceExtent(value(depth)); return holes.add(input) }
add(holes.createSimpleInput(value("5 mm")), 1.5, "12 mm")
add(holes.createCounterboreInput(value("5 mm"), value("9 mm"), value("4 mm")), 4.5, "15 mm")
add(holes.createCountersinkInput(value("5 mm"), value("10 mm"), value("90 deg")), 7.5, "15 mm")
return measure()
