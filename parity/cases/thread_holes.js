// Tapped holes: blind, through, under a counterbore and in a countersink, to a length or all the way, one left-handed.
box(0, 0, 12, 3, "20 mm")
const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
const tap = (input, x, depth, info, reach) => {
  input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 1.5, 2))))
  if (depth) input.setDistanceExtent(value(depth)); else input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
  input.setToTappedHole(info)
  if (reach) input.setLengthAndOffset(...reach.map(value)); else input.isFullLength = true
  return holes.add(input)
}
const plain = () => holes.createSimpleInput(value("8.5 mm")), bored = () => holes.createCounterboreInput(value("6.8 mm"), value("14 mm"), value("5 mm"))
tap(plain(), 1, "15 mm", screw("M10x1.5", "6H", true))
tap(plain(), 3, null, screw("M10x1.25", "6H", true, false))
tap(plain(), 5, "15 mm", screw("M10x1.5", "6H", true), ["10 mm", "0 mm"])
tap(bored(), 7, null, screw("M8x1.25", "6H", true))
tap(bored(), 9, "16 mm", screw("M8x1.25", "6H", true), ["14 mm", "0 mm"])
tap(holes.createCountersinkInput(value("5 mm"), value("10 mm"), value("90 deg")), 11, "12 mm", screw("M6x1", "6H", true))
return measure()