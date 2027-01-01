// Sketches on the flat ends of bodies with spline sides, which bring the splines along, and what is made of their
// profiles: joined on top, cut into the end, from an edge projected onto another plane, and beside a cut.
const spline = (s, list) => s.sketchCurves.sketchFittedSplines.add(collection(list.map(([x, y]) => point(x, y, 0))))
const under = (s, x) => { const c = spline(s, [[x, 2], [x + 1, 3], [x + 4, 2], [x + 6, 3.5]]), a = line(s, c.startSketchPoint, point(x, 0, 0)), b = line(s, a.endSketchPoint, point(x + 6, 0, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const seen = [], on = (b, last) => {
  const s = root.sketches.add(flat(b, "z", last)), kind = (c) => c.objectType.split("::").pop()
  seen.push([count(s.sketchCurves.toArray().map(kind)), s.sketchCurves.toArray().filter((c) => kind(c) === "SketchFixedSpline").map((c) => c.length), s.profiles.toArray().map((p) => +area(p).toFixed(4))])
  return s
}
const largest = (s) => s.profiles.toArray().sort((p, q) => area(q) - area(p))[0]
const wave = sketch(); under(wave, 0); const one = extrude(prof(wave), "20 mm").bodies.item(0), top = on(one, true)
circle(top, 3, 1, 0.4); extrude(largest(top), "10 mm", JOIN)
const blob = sketch(); spline(blob, [[10, 0], [13, 1], [14, 4], [11, 3]]).isClosed = true
const two = extrude(prof(blob), "12 mm").bodies.item(0), low = on(two, false); circle(low, -12.5, 2, 0.6); extrude(largest(low), "-3 mm", CUT)
const steered = sketch(); steered.sketchCurves.sketchControlPointSplines.add([[0, 0], [2, 3], [5, 2], [4, -2], [0, 0]].map(([x, y]) => point(x + 20, y, 0)), F.SplineDegrees.SplineDegreeThree)
const three = extrude(prof(steered), "9 mm").bodies.item(0); extrude(prof(on(three, true)), "4 mm")
const base = sketch(); under(base, 30); const four = extrude(prof(base), "7 mm").bodies.item(0)
const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value("30 mm")); const high = root.sketches.add(root.constructionPlanes.add(input))
const edge = high.project(four.edges.toArray().find((e) => e.geometry.curveType === C.Curve3DTypes.NurbsCurve3DCurveType && e.pointOnEdge.z > 0.5)).item(0)
line(high, edge.startSketchPoint, edge.endSketchPoint); extrude(largest(high), "5 mm")
const last = sketch(); under(last, 40); const five = extrude(prof(last), "11 mm").bodies.item(0)
box(42, -1, 47, 5, "11 mm", CUT); extrude(prof(on(five, true)), "6 mm", JOIN)
return [measure(), seen]
