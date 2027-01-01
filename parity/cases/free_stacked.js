// The same spline and the same ellipse extruded again on top of the first, lower and overlapping: what becomes of
// the faces that go on in each other.
const wave = (s, y) => { const c = s.sketchCurves.sketchFittedSplines.add(collection([[0, 2], [1, 3], [4, 2], [6, 3.5]].map(([a, b]) => point(a, b + y, 0)))), a = line(s, c.startSketchPoint, point(0, y, 0)), b = line(s, a.endSketchPoint, point(6, y, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const oval = (s, y) => s.sketchCurves.sketchEllipses.add(point(15, y, 0), point(18, y, 0), point(15, y + 1.5, 0))
const at = (d) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(d)); return root.sketches.add(root.constructionPlanes.add(i)) }
for (const draw of [wave, oval]) for (const [y, d] of [[0, "10 mm"], [10, "6 mm"]]) {
  const low = sketch(), high = at(d); draw(low, y); draw(high, y); extrude(prof(low), "10 mm"); extrude(prof(high), "10 mm", JOIN)
}
return measure()
