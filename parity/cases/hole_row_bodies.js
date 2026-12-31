// A row of a hole keeps to the bodies of the hole: the copy cuts the upper plate on the right, not the lower.
const plate = (x, z) => {
  const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value(`${z} mm`))
  const s = sketch(root.constructionPlanes.add(level)); rect(s, x, 0, x + 4, 4)
  return extrude(prof(s), "10 mm").bodies.item(0)
}
const [, a, , c] = [plate(0, 0), plate(0, 10), plate(5, 0), plate(5, 10)]
const on = sketch(flat(a, "z", true)), input = root.features.holeFeatures.createSimpleInput(value("10 mm"))
input.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(2, 2, 2))))
input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
input.participantBodies = [a, c]
const hole = root.features.holeFeatures.add(input), rows = root.features.rectangularPatternFeatures
rows.add(rows.createInput(collection([hole]), root.xConstructionAxis, value("2"), value("50 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
return measure()
