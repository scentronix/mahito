// Part of a turn, through the first of two bodies.
box(0, 0, 3, 3, "20 mm"); box(-3, -3, -1, -1, "20 mm")
const s = sketch(XZ), P = (x, z) => s.modelToSketchSpace(point(x, 0, z))
s.sketchCurves.sketchLines.addTwoPointRectangle(P(1, 0.5), P(2, 1.5))
const input = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, CUT)
input.setAngleExtent(false, value("60 deg"))
root.features.revolveFeatures.add(input)
return measure()
