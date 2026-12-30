const s = sketch(XZ), P = (x, z) => s.modelToSketchSpace(point(x, 0, z))
const pts = [P(0, 0), P(2, 0), P(2, 1), P(1, 1.5), P(1, 3), P(0, 3)]
let first = line(s, pts[0], pts[1]), prev = first
for (let i = 2; i < pts.length; i++) prev = line(s, prev.endSketchPoint, pts[i])
line(s, prev.endSketchPoint, first.startSketchPoint)
const input = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, NEW)
input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
return measure()
