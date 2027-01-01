// Copies along edges that were changed since, or not drawn round to the left: shortened by a chamfer, drawn clockwise, of
// an extrusion to both sides, and of one with a hole.
const block = (x, y) => { const s = sketch(); rect(s, x - 0.15, y - 0.05, x + 0.15, y + 0.05); return extrude(prof(s), "2 mm").bodies.item(0) }
const follow = (x, y, body, ...at) => {
  const along = body.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(...at)) < 1e-6), all = root.features.pathPatternFeatures
  all.add(all.createInput(collection([block(x, y)]), root.features.createPath(along, true), value("2"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
}
const cut = box(0, 0, 10, 4, "10 mm").bodies.item(0); chamfer([cut.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(0, 0, 0.5)) < 1e-6)], "5 mm")
follow(5, 1, cut, 5.25, 0, 0); follow(5, 2, cut, 5.25, 0, 1)
const clockwise = (y) => { const s = sketch(), a = line(s, point(0, y, 0), point(0, y + 4, 0)), b = line(s, a.endSketchPoint, point(10, y + 4, 0)), c = line(s, b.endSketchPoint, point(10, y, 0)); line(s, c.endSketchPoint, a.startSketchPoint); return s }
const other = extrude(prof(clockwise(10)), "10 mm").bodies.item(0)
for (const [k, [y, z]] of [[10, 0], [10, 1], [14, 0], [14, 1]].entries()) follow(5, 10.5 + k, other, 5, y, z)
const e = root.features.extrudeFeatures, both = e.createInput(prof(clockwise(30)), NEW); both.setSymmetricExtent(value("10 mm"), true)
const middle = e.add(both).bodies.item(0); for (const [k, [y, z]] of [[30, -0.5], [30, 0.5], [34, -0.5], [34, 0.5]].entries()) follow(5, 30.5 + k, middle, 5, y, z)
const s = sketch(); rect(s, 0, 40, 10, 44); rect(s, 3, 41, 7, 43)
const ring = extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), "10 mm").bodies.item(0)
for (const [k, [y, z]] of [[41, 0], [41, 1], [43, 0], [43, 1]].entries()) follow(5, 40.3 + k, ring, 5, y, z)
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
return measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
