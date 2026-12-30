box(0, 0, 3, 3, "10 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
const input = holes.createSimpleInput(value("6 mm"))
input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(1.5, 1.5, 1))))
input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
holes.add(input)
return measure()
