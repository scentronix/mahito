// A rod and a ring joined 23 m from the origin, where rounding is larger than a corner of a facet.
const on = (from, d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(from, value(d)); return sketch(root.constructionPlanes.add(i)) }
const a = on(XZ, -1800.25); circle(a, -799.5, 1199.75, 0.75); extrude(prof(a), 0.75)
const b = on(XY, -1200.5), axis = line(b, point(-799.1675, -1801.5, 0), point(-799.1675, -1799.5, 0)); axis.isConstruction = true
circle(b, -797.9175, -1800.5, 0.5)
const input = root.features.revolveFeatures.createInput(prof(b), axis, JOIN); input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
return measure()
