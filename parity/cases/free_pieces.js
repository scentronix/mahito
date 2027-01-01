// Outlines with an ellipse or a spline in pieces: arcs of one ellipse in a row are one side, two halves of one
// spline are two, and a line that ends on a spline does not divide it. Extruded, and turned about the x axis. Last, what a
// line leaves of a spline, on top of all of it.
const turn = (s) => { const list = root.features.revolveFeatures, i = list.createInput(prof(s), root.xConstructionAxis, NEW); i.setAngleExtent(false, value("90 deg")); return list.add(i) }
const arcs = (s, x, y, k, stops) => {
  let last, first; const c = point(x, y, 0)
  stops.slice(1).forEach((to, i) => {
    const from = stops[i], arc = s.sketchCurves.sketchEllipticalArcs.addByAngle(c, vector(3 * k, 0, 0), vector(0, 1.5 * k, 0), from, to - from)
    if (last) last.endSketchPoint.merge(arc.startSketchPoint); else first = arc
    last = arc
  })
  return [first, last]
}
const cut = (s, x, k) => { const [a, b] = arcs(s, x, 5, k, [0.3, 1.2, 2.5]); line(s, b.endSketchPoint, a.startSketchPoint) }
const one = sketch(); cut(one, 0, 1); extrude(prof(one), "10 mm")
const two = sketch(); cut(two, 10, 0.9); turn(two)
// Half of a control point spline, and the other half.
const leaf = (s, x, k) => {
  const of = (list) => s.sketchCurves.sketchControlPointSplines.add(list.map((p) => Array.isArray(p) ? point(x + p[0] * k, 4 + p[1] * k, 0) : p), F.SplineDegrees.SplineDegreeThree)
  const a = of([[0, 0], [0.5, 1], [1.25, 1.5], [2, 1.5]]), b = of([a.endSketchPoint, [2.75, 1.5], [3.5, 1], [4, 0]]); line(s, b.endSketchPoint, a.startSketchPoint)
}
const three = sketch(); leaf(three, 20, 1); extrude(prof(three), "10 mm")
const four = sketch(); leaf(four, 30, 0.9); turn(four)
const five = sketch(), c = five.sketchCurves.sketchFittedSplines.add(collection([[40, 2], [41, 3], [44, 2], [46, 3.5]].map(([x, y]) => point(x, y, 0))))
const a = line(five, c.startSketchPoint, point(40, 0, 0)), b = line(five, a.endSketchPoint, point(46, 0, 0)); line(five, b.endSketchPoint, c.endSketchPoint)
line(five, point(43, 0, 0), point(43, 5, 0)); extrude(collection(five.profiles.toArray()), "10 mm")
const wave = (s, x, high) => { const c = s.sketchCurves.sketchFittedSplines.add(collection([[0, 2], [1, 3], [4, 2], [6, 3.5]].map(([a, b]) => point(x + a, b, 0)))), a = line(s, c.startSketchPoint, point(x, 0, 0)), b = line(s, a.endSketchPoint, point(x + 6, 0, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value("10 mm"))
const low = sketch(), high = root.sketches.add(root.constructionPlanes.add(input)); wave(low, 50); wave(high, 50); line(high, point(53, -1, 0), point(53, 5, 0))
extrude(prof(low), "10 mm"); extrude(high.profiles.toArray().sort((p, q) => p.boundingBox.minPoint.x - q.boundingBox.minPoint.x)[0], "10 mm", JOIN)
return measure()
