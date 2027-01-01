// A leaning cone cut out of a rod leaves two pieces, and at the rim of the top a splinter of 27 µm high.
rod(0, 0, 1.9, 0.7)
const i = root.constructionPlanes.createInput(); i.setByOffset(XZ, value(0.06)); const s = sketch(root.constructionPlanes.add(i))
const lean = 39 * Math.PI / 180, c = Math.cos(lean), n = Math.sin(lean)
const at = (r, h) => s.modelToSketchSpace(point(0.1 + h * n + r * c, 0.06, 0.51 + h * c - r * n))
const p = [at(0, 0), at(0, 3.1), at(2.2, 0)], axis = p.map((q, i) => line(s, q, p[(i + 1) % 3]))[0]
const input = root.features.revolveFeatures.createInput(prof(s), axis, CUT); input.setAngleExtent(false, value("360 deg"))
root.features.revolveFeatures.add(input)
return measure().map((b) => ({ volume: b.volume, area: b.area, min: b.min, max: b.max, faces: Object.values(b.faces).reduce((a, n) => a + n, 0), vertices: b.vertices,
  freeForm: Object.keys(b.edges).filter((kind) => kind === 'NurbsCurve3D') }))
