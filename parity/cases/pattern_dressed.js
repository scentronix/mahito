// Fillets, chamfers, a shell and combines that are repeated together with what they work on.
const rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures, X = root.xConstructionAxis
const level = (z, base = XY) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, value(z)); return root.constructionPlanes.add(i) }
const block = (z, h, x0, y0, x1, y1, op) => { const s = sketch(level(z)); rect(s, x0, y0, x1, y1); return extrude(prof(s), h, op) }
const three = (...what) => {
  const input = rows.createInput(collection(what), X, value("3"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
  input.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); return rows.add(input)
}
const edge = (b, x, y, z) => b.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
const plate = (y) => box(0, y, 10, y + 4, "10 mm").bodies.item(0), boss = (y) => block("10 mm", "10 mm", 1, y + 1.5, 2, y + 2.5, JOIN)
{ const p = plate(0), b = boss(0); three(b, fillet([edge(p, 1, 1.5, 1.5)], "2 mm"), fillet([edge(p, 2, 2, 1)], "1 mm")) }
{ const p = plate(10), b = boss(10); three(b, chamfer([edge(p, 1.5, 11.5, 2)], "2 mm")) }
{ const p = plate(20), b = boss(20), f = fillet([edge(p, 1, 21.5, 1.5)], "2 mm"); mirrors.add(mirrors.createInput(collection([b, f]), level("50 mm", YZ))) }
{
  const b = box(0, 30, 2, 32, "20 mm"), input = root.features.shellFeatures.createInput(collection([flat(b.bodies.item(0), "z", true)]), false)
  input.insideThickness = value("2 mm"); three(b, root.features.shellFeatures.add(input))
}
for (const [y, operation] of [[40, CUT], [50, JOIN]]) {
  const p = plate(y), t = block("-10 mm", "30 mm", 1, y + 1, 2, y + 2, NEW)
  const input = root.features.combineFeatures.createInput(p, collection([t.bodies.item(0)])); input.operation = operation
  three(t, root.features.combineFeatures.add(input))
}
return measure()
