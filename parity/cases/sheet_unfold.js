// Bends rolled out and bent again: as they were, with what was cut while they were flat, and after a later change.
const { unfoldFeatures: unfolds, refoldFeatures: refolds } = root.features, out = {}
const under = (b) => b.faces.toArray().filter(isPlane).filter((f) => Math.abs(f.pointOnFace.z) < 1e-6).sort((p, q) => q.area - p.area)[0]
const unfold = (b, some = () => true) => {
  const input = unfolds.createInput(under(b)); input.bendFaces = b.faces.toArray().filter((f) => f.geometry.surfaceType === 1 && some(f))
  return unfolds.add(input)
}
const refold = (u) => refolds.add(refolds.createInput(u))
const cut = (...at) => {
  const s = root.sketches.add(XY); rect(s, ...at)
  const input = root.features.extrudeFeatures.createInput(prof(s), CUT); input.setSymmetricExtent(value("40 mm"), true)
  root.features.extrudeFeatures.add(input)
}
const plate = (x) => SM.base([x, 0, x + 6, 4]).bodies.item(0)
// A slot over a bend, one inside it, one from it into the wall, a notch at the edge and a slot in the wall.
const one = plate(0); SM.edge(SM.at(6, 2, 0.25), "15 mm")
const u = unfold(one); out.open = measureBody(one)
cut(5.6, 0.5, 6.9, 0.8); cut(6.1, 1.2, 6.4, 1.5); cut(6.3, 1.9, 7.1, 2.2); cut(5.8, 3.7, 6.8, 5); cut(6.8, 2.6, 7.2, 3.2)
refold(u); out.slots = measureBody(one)
// One bend of two, and a hem.
const two = plate(20); SM.edge([SM.at(26, 2, 0.25), SM.at(20, 2, 0.25)], "15 mm")
const v = unfold(two, (f) => f.centroid.x > 23); out.half = measureBody(two); refold(v)
const hem = plate(40); SM.hem("Open", SM.at(46, 2, 0.25), "8 mm", "2 mm")
const w = unfold(hem); out.hem = measureBody(hem); refold(w)
out.folded = [two, hem].map((b) => measureBody(b))
SM.rule().kFactor = 0.3; SM.rule().thickness.expression = "2 mm"
out.later = [one, two, hem].map((b) => measureBody(b))
return out
