// Copies along a path: a line, a line with a corner, an arc and a circle, and turned as those go.
const { SpacingPatternDistanceType: STEP, ExtentPatternDistanceType: WHOLE } = F.PatternDistanceType
const cube = (x, y) => box(x - 0.5, y - 0.5, x + 0.5, y + 0.5, "10 mm").bodies.item(0)
const curves = (draw) => { const s = sketch(); draw(s.sketchCurves); return s.sketchCurves }
const lines = ([x, y], ...points) => curves(({ sketchLines: l }) => { let from = point(x, y, 0); for (const p of points) from = l.addByTwoPoints(from, point(...p, 0)).endSketchPoint }).sketchLines.item(0)
const quarter = (y, r) => curves((c) => c.sketchArcs.addByCenterStartSweep(point(0, y, 0), point(r, y, 0), Math.PI / 2)).sketchArcs.item(0)
const follow = (what, path, count, distance, { type = STEP, turned = false, both = false } = {}) => {
  const all = root.features.pathPatternFeatures, input = all.createInput(collection([what]), root.features.createPath(path, true), value(count), value(distance), type)
  input.isOrientationAlongPath = turned; input.isSymmetric = both; return all.add(input)
}
follow(cube(1, 2), lines([0, 0], [6, 0]), "4", "50 mm", { type: WHOLE })
follow(cube(6, 7), lines([0, 5], [6, 5]), "3", "20 mm")
follow(cube(0, 10), lines([0, 10], [4, 10], [4, 13]), "6", "13 mm")
follow(cube(0, 20.5), lines([0, 20], [4, 20], [4, 23]), "6", "20 mm", { turned: true })
follow(cube(3, 30), quarter(30, 3), "3", "20 mm")
follow(cube(3, 41), quarter(40, 3), "3", "20 mm", { turned: true })
follow(cube(3, 50), curves((c) => c.sketchCircles.addByCenterRadius(point(0, 50, 0), 3)).sketchCircles.item(0), "4", "40 mm", { turned: true })
follow(cube(20, 73.5), quarter(70, 20), "4", "30 mm", { turned: true, both: true })
follow(cube(20, 82), lines([20, 80], [24, 80], [24, 83], [20, 83], [20, 80]), "4", "35 mm")
const plate = box(0, 59, 8, 68, "10 mm").bodies.item(0), s = root.sketches.addWithoutEdges(flat(plate, "z", true))
const hole = root.features.holeFeatures.createSimpleInput(value("5 mm")); hole.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(5, 61, 1))))
hole.setDistanceExtent(value("5 mm")); const holes = follow(root.features.holeFeatures.add(hole), quarter(60, 5), "3", "25 mm", { turned: true })
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
const all = () => measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
const was = all()
holes.distance.expression = "20 mm"
return [was, all()]
