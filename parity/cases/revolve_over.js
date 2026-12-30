// More than a full turn is a full one, on both sides together as well, and the angle stays as it was
// written. That a symmetric angle counts for each side shows at 100 degrees, which are 200 in all.
const made = [[false, "400 deg"], [false, "-400 deg"], [true, "200 deg"], [true, "100 deg"], [false, "90 deg"]].map(([both, angle], i) => {
  const s = sketch(XZ), P = (x, z) => s.modelToSketchSpace(point(x, 0, z))
  s.sketchCurves.sketchLines.addTwoPointRectangle(P(1, 2 * i), P(2 + i / 10, 2 * i + 1))
  const input = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, NEW)
  input.setAngleExtent(both, value(angle))
  return root.features.revolveFeatures.add(input)
})
made.at(-1).extentDefinition.angle.expression = "720 deg"
// Which way the edges of the symmetric one run in Fusion has no reason to be found, so it is left out.
return measure().map(({ turns, ...rest }) => rest)
