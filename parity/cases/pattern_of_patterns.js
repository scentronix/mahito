// A pattern or mirror of another repeats what that added, and not its original.
const rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures, X = root.xConstructionAxis, Y = root.yConstructionAxis
const level = (z, base = XY) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, value(z)); return root.constructionPlanes.add(i) }
const block = (x, y, size) => { const s = sketch(level("10 mm")); rect(s, x, y, x + size, y + size); return extrude(prof(s), "10 mm", JOIN) }
const row = (what, along, count, distance) => {
  const input = rows.createInput(collection(what), along, value(count), value(distance), F.PatternDistanceType.SpacingPatternDistanceType)
  input.setDirectionTwo(along === X ? Y : X, value("1"), value("0 mm")); return rows.add(input)
}
const mirror = (what, x) => mirrors.add(mirrors.createInput(collection(what), level(x, YZ)))
const edge = (b, x, y, z) => b.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
const plate = (y) => box(0, y, 10, y + 4, "10 mm").bodies.item(0)
{ plate(0); const b = block(0.2, 1.5, 1); row([row([b], X, "2", "20 mm")], X, "2", "50 mm") }
{ plate(10); const b = block(0.2, 11.5, 1); row([b, row([b], X, "2", "20 mm")], X, "2", "50 mm") }
{ plate(20); const b = block(0.2, 20.2, 0.5); row([row([b], X, "3", "30 mm")], Y, "3", "12 mm") }
{ plate(30); const b = block(1, 31.5, 0.5); mirror([mirror([b], "30 mm")], "50 mm") }
{ plate(40); const b = block(1, 41.5, 0.5); mirror([b, mirror([b], "30 mm")], "50 mm") }
{ const p = plate(50), b = block(1, 51.5, 1), f = fillet([edge(p, 1, 51.5, 1.5)], "2 mm"); row([b, f, row([b, f], X, "2", "20 mm")], X, "2", "40 mm") }
return measure()
