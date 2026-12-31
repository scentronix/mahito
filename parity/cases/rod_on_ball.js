// A rod that stands on a ball, beside its middle. It is lowest between two points of its facets, and the
// box goes down to there.
rod(1.4, 0.3, 2.5, 5)
const s = sketch(), axis = line(s, point(-4, 0, 0), point(4, 0, 0)); turning(s, point(0, 0, 0), axis.endSketchPoint, Math.PI)
const input = root.features.revolveFeatures.createInput(prof(s), axis, CUT); input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
return measure()
