// Two plates on each other. The hole on the left goes through the upper one only, the other one through both.
box(0, 0, 8, 4, "10 mm")
const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
const on = sketch(root.constructionPlanes.add(level)); rect(on, 0, 0, 8, 4)
const high = extrude(prof(on), "10 mm").bodies.item(0)
const s = sketch(flat(high, "z", true)), holes = root.features.holeFeatures
const through = (x, bodies) => {
  const input = holes.createSimpleInput(value("10 mm"))
  input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 2, 2))))
  input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
  if (bodies) input.participantBodies = bodies
  holes.add(input)
}
through(2, [high]); through(6)
return measure()
