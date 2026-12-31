// A cone and a rod joined, where the rod goes past a corner of the cone 2.5 µm beside it.
const on = (from, d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(from, value(d)); return sketch(root.constructionPlanes.add(i)) }
const a = on(XY, -0.5), p = [point(-0.5, -0.5, 0), point(-0.5, 0, 0), point(0.25, -0.5, 0)], axis = p.map((q, i) => line(a, q, p[(i + 1) % 3]))[0]
const input = root.features.revolveFeatures.createInput(prof(a), axis, NEW); input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
const b = on(YZ, -0.5); circle(b, -0.5, -0.00025, 1); extrude(prof(b), 1.25, JOIN)
return measure()
