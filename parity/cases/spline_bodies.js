// Splines, extruded: one closed by lines, a closed one, one by control points that ends in a corner, two that end
// in each other, and one that is joined, cut and intersected, with its flat corners rounded.
const p = (list, x) => collection(list.map(([a, b]) => point(a + x, b, 0))), WAVE = [[0, 2], [1, 3], [4, 2], [6, 3.5]]
const under = (s, x, low) => {
  const c = s.sketchCurves.sketchFittedSplines.add(p(WAVE, x)), a = line(s, c.startSketchPoint, point(x, low, 0)), b = line(s, a.endSketchPoint, point(x + 6, low, 0))
  line(s, b.endSketchPoint, c.endSketchPoint)
}
const wave = sketch(); under(wave, 0, 0); extrude(prof(wave), "20 mm")
const blob = sketch(); blob.sketchCurves.sketchFittedSplines.add(p([[0, 0], [3, 1], [4, 4], [1, 3]], 10)).isClosed = true; extrude(prof(blob), "-12 mm")
const steered = sketch(); steered.sketchCurves.sketchControlPointSplines.add([[0, 0], [2, 3], [5, 2], [4, -2], [0, 0]].map(([x, y]) => point(x + 20, y, 0)), F.SplineDegrees.SplineDegreeThree)
extrude(prof(steered), "9 mm")
const leaf = sketch(), one = leaf.sketchCurves.sketchFittedSplines.add(p([[0, 0], [2, 1], [4, 0]], 30))
leaf.sketchCurves.sketchFittedSplines.add(collection([one.startSketchPoint, point(32, -2, 0), one.endSketchPoint])); extrude(prof(leaf), "7 mm")
const base = sketch(); under(base, 40, 0); const block = extrude(prof(base), "10 mm").bodies.item(0)
const over = root.constructionPlanes.createInput(); over.setByOffset(XY, value("2 mm"))
const tool = (draw, h, op, on = XY) => {
  const s = root.sketches.add(on); draw(s); const input = root.features.extrudeFeatures.createInput(prof(s), op)
  input.setDistanceExtent(false, value(h)); input.participantBodies = [block]; root.features.extrudeFeatures.add(input)
}
tool((s) => circle(s, 43, 2.4, 0.9), "20 mm", JOIN, root.constructionPlanes.add(over))
tool((s) => { s.sketchCurves.sketchFittedSplines.add(p([[1.2, 0.4], [1.9, 0.9], [1.8, 1.9], [0.9, 1.5]], 40)).isClosed = true }, "30 mm", CUT)
tool((s) => rect(s, 39, -1, 45, 2.6), "15 mm", INTERSECT)
fillet(block.edges.toArray().filter(along("z")).filter((e) => { const { x, y } = e.pointOnEdge; return x < 40.001 && y < 0.001 }), "3 mm")
return measure()
