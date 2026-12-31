// Two cones and a ring joined, whose faces nearly meet: one body, and not the ring in a body of its own.
const on = (from, d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(from, value(d)); return sketch(root.constructionPlanes.add(i)) }
const turned = (s, axis, op) => { const i = root.features.revolveFeatures.createInput(prof(s), axis, op); i.setAngleExtent(false, value("360 deg")); root.features.revolveFeatures.add(i) }
const outline = (s, p) => p.map(([x, y], i) => line(s, point(x, y, 0), point(...p[(i + 1) % p.length], 0)))
const a = on(YZ, -0.504024); turned(a, outline(a, [[0.25, 0.000772], [0.25, 1.000772], [0.5, 1.000772], [1, 0.000772]])[0], NEW)
const b = on(XZ, -0.25); turned(b, outline(b, [[0.001545, 0.75], [0.001545, 1.5], [0.749212, 0.75]])[0], JOIN)
const c = on(XZ, -0.502937), axis = line(c, point(-0.0001, -0.25401, 0), point(-0.0001, 1.74599, 0)); axis.isConstruction = true
circle(c, 0.7499, 0.74599, 0.25); turned(c, axis, JOIN)
return measure()
