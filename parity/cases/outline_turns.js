// The lines of an outline run round their face, seen from outside. A triangle hangs on the first point of one, on a
// face that looks up, one that looks down, a half round one, a side, and one that is projected onto another plane.
// When the blocks go the other way, the first three and the last look the other way, and the point is at the other end.
const blocks = [], spot = (s, x, y) => { const p = s.modelToSketchSpace(point(x, y, 0)); return point(p.x, p.y, 0) }
const block = (s) => { const f = extrude(prof(s), "10 mm"); blocks.push(f); return f.bodies.item(0) }
const slab = (x) => { const s = sketch(); rect(s, x - 2, -1.5, x + 2, 1.5); return block(s) }
// The line of an outline that lies furthest along x, or along z.
const last = (s, axis) => {
  const at = (l) => l.startSketchPoint.worldGeometry[axis] + l.endSketchPoint.worldGeometry[axis]
  return s.sketchCurves.sketchLines.toArray().reduce((a, b) => (at(b) > at(a) + 1e-6 ? b : a))
}
const pin = (s, from, p, q, height) => {
  const one = line(s, from, p), two = line(s, one.endSketchPoint, q), three = line(s, two.endSketchPoint, one.startSketchPoint)
  const own = s.profiles.toArray().sort((a, b) => area(a) - area(b)).find((p) => p.profileLoops.item(0).profileCurves.count === 3)
  extrude(own, height); return [one.endSketchPoint, two.endSketchPoint, three]
}
const held = (s, x, height) => {
  const [p, q] = pin(s, last(s, "x").startSketchPoint, spot(s, x + 0.5, 0), spot(s, x + 0.2, 0.7), height)
  p.isFixed = q.isFixed = true
}
held(sketch(flat(slab(0), "z", true)), 0, "2 mm")
held(sketch(flat(slab(8), "z", false)), 8, "3 mm")
const half = sketch(), bow = turning(half, point(16, 0, 0), point(16, 1.5, 0), Math.PI); line(half, bow.endSketchPoint, bow.startSketchPoint)
const end = sketch(flat(block(half), "z", true)), [p, q] = pin(end, last(end, "x").startSketchPoint, spot(end, 15.2, 0.1), spot(end, 15.3, 0.6), "4 mm")
p.isFixed = q.isFixed = true
const side = sketch(flat(slab(24), "x", true)), top = last(side, "z"), low = side.sketchCurves.sketchLines.toArray().filter((l) => l.startSketchPoint.worldGeometry.z + l.endSketchPoint.worldGeometry.z < 1e-6)[0]
const beside = side.sketchCurves.sketchLines.toArray().find((l) => ![top, low].some((o) => o.equals(l)) && [l.startSketchPoint, l.endSketchPoint].every((p) => !p.equals(top.startSketchPoint)))
const middle = (l) => { const [a, b] = [l.startSketchPoint.geometry, l.endSketchPoint.geometry]; return point((a.x + b.x) / 2, (a.y + b.y) / 2, 0) }
const [on, under] = pin(side, top.startSketchPoint, middle(beside), middle(low), "5 mm")
side.geometricConstraints.addMidPoint(on, beside); side.geometricConstraints.addMidPoint(under, low)
const above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm"))
const thrown = slab(32), cast = sketch(root.constructionPlanes.add(above)); cast.project(flat(thrown, "z", true)); held(cast, 32, "6 mm")
const seen = [measure()]
for (const to of ["-10 mm", "10 mm"]) { for (const f of blocks) f.extentOne.distance.expression = to; seen.push(measure()) }
return seen
