// Copies along a path of what is nearer to its end, and along edges: where the bodies are, as the transforms of the
// pattern's elements say something else then. And an edge that is rounded in a copy over more than in the original.
const STEP = F.PatternDistanceType.SpacingPatternDistanceType
const block = (x, y) => { const s = sketch(); rect(s, x - 0.15, y - 0.05, x + 0.15, y + 0.05); return extrude(prof(s), "2 mm").bodies.item(0) }
const curves = (draw) => { const s = sketch(); return draw(s.sketchCurves) }
const lines = (y, ...points) => curves(({ sketchLines: l }) => { let first, from = point(points[0][0], y + points[0][1], 0); for (const [a, b] of points.slice(1)) { const made = l.addByTwoPoints(from, point(a, y + b, 0)); first ??= made; from = made.endSketchPoint } return first })
const follow = (what, path, count, distance, { turned = false, both = false } = {}) => {
  const all = root.features.pathPatternFeatures, input = all.createInput(collection([what]), root.features.createPath(path, true), value(count), value(distance), STEP)
  input.isOrientationAlongPath = turned; input.isSymmetric = both; return all.add(input)
}
follow(block(0.5, 1), lines(0, [6, 0], [0, 0]), "3", "20 mm"); follow(block(5, 12), lines(10, [10, 0], [0, 0]), "3", "10 mm")
follow(block(5.5, 21.5), lines(20, [0, 0], [6, 0], [6, 4]), "4", "20 mm", { turned: true, both: true }); follow(block(3.5, 30.2), lines(30, [0, 0], [6, 0], [6, 1], [3, 1]), "3", "20 mm")
follow(block(0, 43.5), curves((c) => c.sketchArcs.addByCenterStartSweep(point(0, 40, 0), point(3, 40, 0), 1.5)), "3", "20 mm", { turned: true })
const right = (y) => curves((c) => c.sketchArcs.addByCenterStartEnd(point(0, y, 0), point(0, y + 4, 0), point(4, y, 0), vector(0, 0, -1)))
follow(block(0, 53.5), right(50), "3", "10 mm", { turned: true }); follow(block(3.5, 60), right(60), "3", "20 mm", { turned: true })
follow(block(0, 73), curves((c) => c.sketchCircles.addByCenterRadius(point(0, 70, 0), 3)), "4", "47.124 mm", { turned: true })
for (const [i, h] of ["10 mm", "-10 mm"].entries()) {
  const y = 80 + 10 * i, plate = box(0, y, 10, y + 4, h).bodies.item(0)
  for (const [k, [at, z]] of [[0, 0], [0, 1], [4, 0], [4, 1]].entries()) follow(block(k % 2 ? 4 : 6, y + 1 + k / 2), plate.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(5, y + at, i ? -z : z)) < 1e-6), "2", "20 mm")
}
const plate = box(0, 100, 5, 104, "10 mm").bodies.item(0); box(5, 100, 10, 104, "20 mm", JOIN)
const s = sketch(); rect(s, 1, 101, 2, 102); const input = root.features.extrudeFeatures.createInput(prof(s), CUT); input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
const cut = root.features.extrudeFeatures.add(input), round = fillet([plate.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(1, 101, 0.5)) < 1e-6)], "2 mm")
const rows = root.features.rectangularPatternFeatures, row = rows.createInput(collection([cut, round]), root.xConstructionAxis, value("2"), value("60 mm"), STEP)
row.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); rows.add(row)
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
return measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
