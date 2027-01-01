// Round several curves a part goes the way the first was drawn that the path was given. From one curve those that
// follow come first, and it is the last itself. Of two curves that go on from each other it is the other way.
const disc = (x, y) => { const i = root.constructionPlanes.createInput(); i.setByOffset(YZ, value(x)); const s = root.sketches.add(root.constructionPlanes.add(i)), m = s.modelToSketchSpace(point(x, y, 0)); circle(s, m.x, m.y, 0.3); return prof(s) }
const go = (x, y, curves, chain) => {
  const list = root.features.sweepFeatures, input = list.createInput(disc(x, y), root.features.createPath(curves, chain), NEW)
  input.distanceOne = value("0.15"); list.add(input)
}
// Two of the sides are drawn against the others.
const four = (x, y) => {
  const s = sketch(), P = [[-3, -2], [3, -2], [3, 2], [-3, 2]].map(([a, b]) => s.sketchPoints.add(point(x + a, y + b, 0)))
  return [[0, 1], [2, 1], [2, 3], [0, 3]].map(([a, b]) => line(s, P[a], P[b]))
}
for (const k of [0, 1]) go(0, 8 * k - 2, four(0, 8 * k)[k], true)
;[[0, 1, 2, 3], [1, 2, 3, 0]].forEach((order, i) => { const sides = four(0, 20 + 8 * i); go(0, 18 + 8 * i, collection(order.map((k) => sides[k])), false) })
// A line and half a circle below it.
const half = (y, turn) => {
  const s = sketch(), l = line(s, point(turn ? 3 : -3, y, 0), point(turn ? -3 : 3, y, 0)), ends = [l.startSketchPoint, l.endSketchPoint]
  return [l, s.sketchCurves.sketchArcs.addByCenterStartEnd(point(0, y, 0), ...(turn ? ends.reverse() : ends))]
}
;[[0, 0], [0, 1], [1, 0], [1, 1]].forEach(([turn, k], i) => go(0, 40 + 8 * i, half(40 + 8 * i, turn)[k], true))
return measure()
