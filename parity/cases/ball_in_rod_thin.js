// A ball cut out of a rod that is 5 µm thicker: the wall round its middle stays whole.
rod(0, 0, 2.0005, 6)
const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(3)); const s = sketch(root.constructionPlanes.add(i))
const x = 2 * Math.cos(0.3), y = 2 * Math.sin(0.3), axis = line(s, point(-x, -y, 0), point(x, y, 0)); turning(s, point(0, 0, 0), axis.endSketchPoint, Math.PI)
const input = root.features.revolveFeatures.createInput(prof(s), axis, CUT); input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
return measure()
