// Which way the straight edges go at both ends of a sweep's copies, by what a pattern about each of them turns.
const single = (input) => { if ("quantityTwo" in input) input.quantityTwo = value("1"); return input } // Fusion would make three rows.
const rings = root.features.circularPatternFeatures, rows = root.features.rectangularPatternFeatures, mirrors = root.features.mirrorFeatures
const copies = (made, far) => {
  const round = rings.createInput(collection([made]), root.zConstructionAxis)
  round.quantity = value("3"); round.totalAngle = value("360 deg"); rings.add(round)
  rows.add(single(rows.createInput(collection([made]), root.zConstructionAxis, value("2"), value(far), F.PatternDistanceType.SpacingPatternDistanceType)))
  mirrors.add(mirrors.createInput(collection([made]), XZ))
}
// Two of its lines are drawn against the other two.
const bar = (y) => {
  const s = sketch(), at = (a, b) => point(1 + a, y + b, 0)
  for (const [a, b, c, d] of [[0, 0, 1.5, 0], [1.5, 1, 1.5, 0], [1.5, 1, 0, 0.7], [0, 0, 0, 0.7]]) line(s, at(a, b), at(c, d))
  return sweep(prof(s), line(sketch(XZ), point(1, 0, 0), point(1, -2, 0)))
}
copies(bar(3), "50 mm")
copies(bar(6).bodies.item(0), "60 mm")
const block = box(30, 0, 31, 2, "5 mm").bodies.item(0), middle = (e) => { const [a, b] = ends(e); return (a.x + b.x) * Math.PI + a.y + b.y }; let by = 20
const bars = root.bRepBodies.toArray().filter((b) => b !== block && b.name !== block.name)
for (const body of bars) for (const end of ["minPoint", "maxPoint"]) {
  const z = body.boundingBox[end].z
  for (const e of body.edges.toArray().filter((e) => isLine(e) && ends(e).every((p) => Math.abs(p.z - z) < 1e-6)).sort((a, b) => middle(a) - middle(b))) {
    const i = rings.createInput(collection([block]), e); i.quantity = value("2"); i.totalAngle = value(`${(by += 2)} deg`); rings.add(i)
  }
}
return measure()
