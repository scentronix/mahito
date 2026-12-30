// Fusion turns a profile towards its sketch's normal, whichever side of the axis it is on.
const turn = (plane, axis, from, to, angle) => {
  const s = sketch(plane), P = (p) => s.modelToSketchSpace(point(...p))
  s.sketchCurves.sketchLines.addTwoPointRectangle(P(from), P(to))
  const input = root.features.revolveFeatures.createInput(prof(s), axis, NEW)
  input.setAngleExtent(false, value(angle))
  root.features.revolveFeatures.add(input)
}
turn(XZ, root.zConstructionAxis, [-12, 0, 0], [-10, 0, 1], "90 deg")
turn(XY, root.yConstructionAxis, [5, 1, 0], [6, 2, 0], "35 deg")
turn(XY, root.xConstructionAxis, [1, -9, 0], [2, -8, 0], "-50 deg")
return measure()
