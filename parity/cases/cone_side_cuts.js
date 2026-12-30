// A plane along the axis of a cone cuts it in a hyperbola. Close to the axis that is nearly straight
// and at the rim it is short, and both are as close to a circle as that. Neither is one.
for (const [i, off] of [0.003, 0.3, 1.45].entries()) {
  const s = sketch(XZ), P = (x, z) => s.modelToSketchSpace(point(4 * i + x, 0, z)), axis = line(s, P(0, 0), P(0, 2))
  const top = line(s, axis.endSketchPoint, P(0.4, 2)), slope = line(s, top.endSketchPoint, P(1.5, 0))
  line(s, slope.endSketchPoint, axis.startSketchPoint)
  const input = root.features.revolveFeatures.createInput(prof(s), axis, NEW)
  input.setAngleExtent(false, value("360 deg"))
  root.features.revolveFeatures.add(input)
  box(4 * i + off, -2, 4 * i + 2, 2, "20 mm", CUT)
}
return measure()
